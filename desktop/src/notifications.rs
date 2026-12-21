//! Opt-in, bounded notification delivery. Never pass peer data to the OS.
use sharecraft::{diagnostics::{self,Event},manager::Phase};
use std::{sync::{Arc,atomic::{AtomicBool,AtomicU64,Ordering},mpsc::{self,Receiver,SyncSender}},thread,time::{Duration,Instant}};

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
#[derive(Clone,Copy)]
struct Request{notice:Notice,generation:u64,epoch:u64}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Navigation{Review,Devices,Transfers}
fn navigation(notice:Notice,action:&str)->Option<Navigation>{
    if !matches!(action,"default"|"open"){return None;}
    match notice{Notice::Review=>Some(Navigation::Review),Notice::Invitation=>Some(Navigation::Devices),Notice::Finished=>Some(Navigation::Transfers),Notice::Test=>None}
}
fn valid_action(request:&Request,generation:&AtomicU64,review:&AtomicU64,invitation:&AtomicU64)->bool{
    request.generation%2==1&&generation.load(Ordering::Acquire)==request.generation&&current_notice(request,review,invitation)
}
#[cfg(any(all(unix,not(target_os="macos")),test))]
struct WaitSlot(Arc<AtomicBool>);
#[cfg(any(all(unix,not(target_os="macos")),test))]
impl Drop for WaitSlot{fn drop(&mut self){self.0.store(false,Ordering::Release);}}
fn current_notice(request:&Request,review:&AtomicU64,invitation:&AtomicU64)->bool{
    match request.notice{
        Notice::Review=>request.epoch==review.load(Ordering::Acquire),
        Notice::Invitation=>request.epoch==invitation.load(Ordering::Acquire),
        _=>true,
    }
}
// Store the submission generation with the result. An in-flight OS request
// from a previous opt-in must never appear as the new opt-in's result.
fn status_value(generation:u64,status:u64)->u64{(generation<<2)|status}
fn current_status(value:u64,generation:u64)->u64{if value>>2==generation{value&3}else{0}}
pub struct Notifier{
    actions:Receiver<(Request,Navigation)>,
    tx:Option<SyncSender<Request>>,generation:Arc<AtomicU64>,status:Arc<AtomicU64>,
    allow_requests:bool,allow_results:bool,review:bool,invitation:bool,finished:bool,next:Instant,
    review_epoch:Arc<AtomicU64>,invitation_epoch:Arc<AtomicU64>,review_live:bool,invitation_live:bool,
    next_kind:usize,shutdown:Arc<AtomicBool>,
}
impl Notifier{
    pub fn new(enabled:bool)->Self{
        let (tx,rx)=mpsc::sync_channel::<Request>(1);
        let (action_tx,actions)=mpsc::sync_channel(4);
        #[cfg(all(unix,not(target_os="macos")))]
        let waiting:[Arc<AtomicBool>;2]=std::array::from_fn(|_|Arc::new(AtomicBool::new(false)));
        let shutdown=Arc::new(AtomicBool::new(false));let worker_shutdown=shutdown.clone();
        let generation=Arc::new(AtomicU64::new(u64::from(enabled)));
        let status=Arc::new(AtomicU64::new(0));
        let worker_generation=generation.clone();let worker_status=status.clone();
        let review_epoch=Arc::new(AtomicU64::new(0));let invitation_epoch=Arc::new(AtomicU64::new(0));
        let worker_review=review_epoch.clone();let worker_invitation=invitation_epoch.clone();
        let worker=thread::Builder::new().name("desktop-notifications".into()).spawn(move||{
            #[cfg(windows)]
            let mut delivery=WindowsDelivery::new();
            #[cfg(target_os="macos")]
            let mut delivery=MacDelivery::new();
            loop{
                if worker_shutdown.load(Ordering::Acquire){break;}
                #[cfg(target_os="macos")]
                delivery.prune(&worker_generation,&worker_review,&worker_invitation);
                #[cfg(windows)]
                if let Ok(delivery)=delivery.as_mut(){delivery.prune(&worker_generation,&worker_review,&worker_invitation);}
                let request=match rx.recv_timeout(Duration::from_secs(1)){
                    Ok(request)=>request,
                    Err(mpsc::RecvTimeoutError::Timeout)=>continue,
                    Err(mpsc::RecvTimeoutError::Disconnected)=>break,
                };
                if worker_shutdown.load(Ordering::Acquire){break;}
                if request.generation%2!=1||worker_generation.load(Ordering::Acquire)!=request.generation{continue;}
                if !current_notice(&request,&worker_review,&worker_invitation){continue;}
                // One live action waiter per pending category. A desktop that never closes
                // its notification cannot starve passive notification delivery.
                #[cfg(windows)]
                let outcome=delivery.as_mut().map_err(|_|std::io::Error::other("Windows notification runtime unavailable")).and_then(|delivery|delivery.show(request,action_tx.clone(),
                    worker_generation.clone(),worker_review.clone(),worker_invitation.clone(),worker_shutdown.clone()));
                #[cfg(target_os="macos")]
                let outcome=delivery.show(request,action_tx.clone(),worker_generation.clone(),worker_review.clone(),worker_invitation.clone(),worker_shutdown.clone());
                #[cfg(all(unix,not(target_os="macos")))]
                let success=if request.notice==Notice::Finished{
                    unix_result::submit(||valid_action(&request,&worker_generation,&worker_review,&worker_invitation)).is_ok()
                }else{
                let waiting=&waiting[usize::from(request.notice==Notice::Invitation)];
                let interactive=request.notice!=Notice::Test&&waiting.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).is_ok();
                let slot=interactive.then(||WaitSlot(waiting.clone()));
                let n=notification(request.notice,interactive);
                match wait_bounded(n.show_async(),Instant::now()+Duration::from_secs(10),||!worker_shutdown.load(Ordering::Acquire)&&valid_action(&request,&worker_generation,&worker_review,&worker_invitation)){
                    Some(Ok(handle))=>{
                        if let Some(slot)=slot{
                            let tx=action_tx.clone();let generation=worker_generation.clone();let review=worker_review.clone();let invitation=worker_invitation.clone();let shutdown=worker_shutdown.clone();
                            let _=thread::Builder::new().name("notification-action".into()).spawn(move||{
                                let _slot=slot;
                                let expires=Instant::now()+toast_ttl(request.notice);
                                let route=|action:&str|{
                                    if Instant::now()<expires&&!shutdown.load(Ordering::Acquire)&&valid_action(&request,&generation,&review,&invitation){
                                        if let Some(route)=navigation(request.notice,action){let _=tx.try_send((request,route));}
                                    }
                                };
                                #[cfg(all(unix,not(target_os="macos")))]
                                {
                                    // The pinned notify-rust default uses zbus. Drop the
                                    // action future on expiry/opt-out instead of leaking a
                                    // permanent action slot when a daemon ignores timeout.
                                    let future=handle.wait_for_action_async(|response|match response{
                                        notify_rust::NotificationResponse::Default=>route("default"),
                                        notify_rust::NotificationResponse::Action(action)=>route(action),
                                        _=>{},
                                    });
                                    if wait_bounded(future,expires,||!shutdown.load(Ordering::Acquire)&&valid_action(&request,&generation,&review,&invitation)).is_none(){
                                        let _=wait_bounded(handle.close_async(),Instant::now()+Duration::from_secs(2),||true);
                                    }
                                }
                            });
                        }
                        true
                    }
                    _=>false
                }
                };
                #[cfg(any(windows,target_os="macos"))]
                let code=match outcome{
                    Ok(())=>1,
                    Err(e) if e.kind()==std::io::ErrorKind::PermissionDenied=>3,
                    Err(e)=>{eprintln!("ShareCraft notification: {e}");2}
                };
                #[cfg(all(unix,not(target_os="macos")))]
                let code=if success{1}else{2};
                let success=code==1;
                worker_status.store(status_value(request.generation,code),Ordering::Release);
                diagnostics::record(if success{Event::NotificationSubmitted}else{Event::NotificationFailed});
            }
            #[cfg(windows)]
            if let Ok(delivery)=delivery.as_mut(){delivery.finish(&worker_generation);}
            #[cfg(target_os="macos")]
            delivery.finish(&worker_generation);
        });
        let tx=if worker.is_ok(){Some(tx)}else{None};
        Self{actions,tx,generation,status,allow_requests:true,allow_results:true,review:false,invitation:false,finished:false,next:Instant::now(),review_epoch,invitation_epoch,review_live:false,invitation_live:false,next_kind:0,shutdown}
    }
    pub fn set_enabled(&mut self,enabled:bool){
        let current=self.generation.load(Ordering::Acquire);
        if (current%2==1)!=enabled{self.generation.fetch_add(1,Ordering::AcqRel);}
        #[cfg(all(unix,not(target_os="macos"),not(test)))]
        if !enabled{unix_result::invalidate();}
        if !enabled{self.review=false;self.invitation=false;self.finished=false;self.review_live=false;self.invitation_live=false;self.review_epoch.fetch_add(1,Ordering::AcqRel);self.invitation_epoch.fetch_add(1,Ordering::AcqRel);}
    }
    pub fn categories(&mut self,requests:bool,results:bool){
        if self.allow_requests==requests&&self.allow_results==results{return;}
        self.allow_requests=requests;self.allow_results=results;
        if !requests{
            self.review=false;self.invitation=false;self.review_live=false;self.invitation_live=false;
            self.review_epoch.fetch_add(1,Ordering::AcqRel);self.invitation_epoch.fetch_add(1,Ordering::AcqRel);
        }
        if !results{self.finished=false;}
    }
    pub fn observe(&mut self,phase:Phase){
        if self.generation.load(Ordering::Acquire)%2==0{return;}
        match notice_for(phase){Some(Notice::Review) if self.allow_requests=>{self.review=true;self.review_live=true;},Some(Notice::Finished) if self.allow_results=>self.finished=true,_=>{}}
    }
    #[cfg(feature="remote-connectivity")]
    pub fn observe_invitation(&mut self){if self.allow_requests&&self.generation.load(Ordering::Acquire)%2==1{self.invitation=true;self.invitation_live=true;}}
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
        // Coalesce each category and rotate after successful enqueue so a
        // continuous series of review requests cannot starve result alerts.
        for offset in 0..3{
            let index=(self.next_kind+offset)%3;
            let (pending,notice)=match index{0=>(self.review,Notice::Review),1=>(self.invitation,Notice::Invitation),_=>(self.finished,Notice::Finished)};
            if pending{
                if self.enqueue(notice){
                    match index{0=>self.review=false,1=>self.invitation=false,_=>self.finished=false}
                    self.next_kind=(index+1)%3;
                }
                break;
            }
        }
    }
    pub fn next_navigation(&self)->Option<Navigation>{
        for _ in 0..4{
            let (request,route)=self.actions.try_recv().ok()?;
            if valid_action(&request,&self.generation,&self.review_epoch,&self.invitation_epoch){return Some(route);}
        }
        None
    }
    pub fn test(&mut self)->bool{
        self.enqueue(Notice::Test)
    }
    pub fn label(&self)->&'static str{
        if self.generation.load(Ordering::Acquire)%2==0{return "Notifications disabled";}
        if self.tx.is_none(){return "Notification worker unavailable";}
        match current_status(self.status.load(Ordering::Acquire),self.generation.load(Ordering::Acquire)){
            0=>"Notifications enabled; not yet submitted",
            1=>"Last notification submitted to OS (display not guaranteed)",
            3=>"Notifications blocked or authorization timed out. Allow ShareCraft in system notification settings and retry.",
            #[cfg(windows)]
            2=>"Windows could not submit the alert. Repair the Start menu launcher and retry.",
            #[cfg(target_os="macos")]
            2=>"Open the signed ShareCraft.app bundle from Applications and retry the alert.",
            #[cfg(all(unix,not(target_os="macos")))]
            2=>"Check that the desktop notification service is running.",
            _=>"Notification worker unavailable",
        }
    }
}
impl Drop for Notifier{
    fn drop(&mut self){
        // Normal exit is not opt-out. Preserve eligible generic result alerts
        // for cold activation, but stop worker submission and live callbacks.
        self.shutdown.store(true,Ordering::Release);drop(self.tx.take());
    }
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
// The package family is supplied by Windows, then constrained before XML
// insertion. Restrict protocol activation to this exact installed package.
#[cfg(any(windows,test))]
fn toast_xml(notice:Notice,aumid:&str)->Option<String>{
    let (family,app)=aumid.split_once('!')?;
    if app!="ShareCraft"||!family.starts_with("ShareCraft.Desktop_")||family.len()>255
        ||!family.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'_'|b'-')){return None;}
    let (title,body)=notice.text();
    let uri=crate::launch_args::NOTIFICATION_URI;
    // Text is fixed by Notice::text; no interpolated peer, file or user data.
    Some(format!(r#"<toast activationType="protocol" launch="{uri}" protocolActivationTargetApplicationPfn="{family}"><visual><binding template="ToastGeneric"><text>{title}</text><text>{body}</text></binding></visual><actions><action content="Open ShareCraft" arguments="{uri}" activationType="protocol" protocolActivationTargetApplicationPfn="{family}"/></actions></toast>"#))
}
// A portable application uses its own managed Start-menu AUMID and a
// foreground callback. No global URI handler or COM server is installed.
#[cfg(any(windows,test))]
fn portable_result_xml()->String{
    let (title,body)=Notice::Finished.text();
    let uri=crate::launch_args::PORTABLE_NOTIFICATION_URI;
    format!(r#"<toast launch="{uri}" activationType="protocol"><visual><binding template="ToastGeneric"><text>{title}</text><text>{body}</text></binding></visual><actions><action content="Open ShareCraft" arguments="{uri}" activationType="protocol"/></actions></toast>"#)
}
#[cfg(any(windows,test))]
fn portable_toast_xml(notice:Notice)->String{
    let (title,body)=notice.text();
    let actions=if notice==Notice::Test{""}else{r#"<actions><action content="Open ShareCraft" arguments="open" activationType="foreground"/></actions>"#};
    format!(r#"<toast launch="open" activationType="foreground"><visual><binding template="ToastGeneric"><text>{title}</text><text>{body}</text></binding></visual>{actions}</toast>"#)
}
fn toast_ttl(notice:Notice)->Duration{
    Duration::from_secs(match notice{Notice::Review|Notice::Invitation=>120,Notice::Finished=>600,Notice::Test=>30})
}
#[cfg(windows)]
mod windows_delivery{
    use super::*;
    use windows::{core::{HSTRING,IInspectable,Interface},Data::Xml::Dom::XmlDocument,
        Foundation::{DateTime,IReference,PropertyValue,TypedEventHandler},
        UI::Notifications::{NotificationSetting,ToastNotification,ToastNotificationManager,ToastNotifier},
        Win32::System::WinRT::{RoInitialize,RoUninitialize,RO_INIT_MULTITHREADED}};
    fn fail(_:windows::core::Error)->std::io::Error{std::io::Error::other("native notification submission failed")}
    struct Apartment;
    impl Drop for Apartment{fn drop(&mut self){unsafe{RoUninitialize();}}}
    struct Active{
        request:Request,toast:ToastNotification,notifier:ToastNotifier,token:Option<i64>,expires:Instant,cold:bool,
    }
    impl Active{
        fn hide(&self){let _=self.notifier.Hide(&self.toast);}
    }
    impl Drop for Active{
        fn drop(&mut self){if let Some(token)=self.token.take(){let _=self.toast.RemoveActivated(token);}}
    }
    pub(super) struct WindowsDelivery{
        active:Vec<Active>,
        _apartment:Apartment, // dropped after all WinRT objects
    }
    impl WindowsDelivery{
        pub(super) fn new()->std::io::Result<Self>{
            unsafe{RoInitialize(RO_INIT_MULTITHREADED)}.map_err(fail)?;
            Ok(Self{active:Vec::with_capacity(4),_apartment:Apartment})
        }
        pub(super) fn prune(&mut self,generation:&AtomicU64,review:&AtomicU64,invitation:&AtomicU64){
            self.active.retain(|active|{
                let keep=Instant::now()<active.expires&&valid_action(&active.request,generation,review,invitation);
                if !keep{active.hide();}
                keep
            });
        }
        pub(super) fn finish(&mut self,generation:&AtomicU64){
            for active in self.active.drain(..){
                if !active.cold||active.request.generation!=generation.load(Ordering::Acquire){active.hide();}
            }
        }
        pub(super) fn show(&mut self,request:Request,actions:SyncSender<(Request,Navigation)>,
            generation:Arc<AtomicU64>,review:Arc<AtomicU64>,invitation:Arc<AtomicU64>,shutdown:Arc<AtomicBool>)->std::io::Result<()>{
            let (aumid,xml,portable)=match packaged_app_id(){
                Ok(id)=>{
                    let xml=toast_xml(request.notice,&id).ok_or_else(||std::io::Error::other("unexpected package identity"))?;
                    (id,xml,false)
                }
                Err(_)=>{
                    let id=crate::integration::portable_notification_id()?.to_owned();
                    let cold=request.notice==Notice::Finished&&crate::integration::portable_cold_activation();
                    (id,if cold{portable_result_xml()}else{portable_toast_xml(request.notice)},!cold)
                },
            };
            let doc=XmlDocument::new().map_err(fail)?;
            doc.LoadXml(&HSTRING::from(xml)).map_err(fail)?;
            let toast=ToastNotification::CreateToastNotification(&doc).map_err(fail)?;
            let tag=match request.notice{Notice::Review=>"review",Notice::Invitation=>"invitation",Notice::Finished=>"result",Notice::Test=>"test"};
            toast.SetGroup(&HSTRING::from("sharecraft")).map_err(fail)?;
            toast.SetTag(&HSTRING::from(tag)).map_err(fail)?;
            toast.SetExpiresOnReboot(true).map_err(fail)?;
            let ttl=toast_ttl(request.notice);
            let seconds=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                .map_err(std::io::Error::other)?.as_secs();
            let ticks=seconds.checked_add(ttl.as_secs()).and_then(|v|v.checked_add(11_644_473_600))
                .and_then(|v|v.checked_mul(10_000_000)).and_then(|v|i64::try_from(v).ok())
                .ok_or_else(||std::io::Error::other("invalid notification expiration"))?;
            let expiration:IReference<DateTime>=PropertyValue::CreateDateTime(DateTime{UniversalTime:ticks}).map_err(fail)?.cast().map_err(fail)?;
            toast.SetExpirationTime(&expiration).map_err(fail)?;
            let notifier=ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(aumid)).map_err(fail)?;
            if notifier.Setting().map_err(fail)?!=NotificationSetting::Enabled{
                return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied,"notifications disabled by Windows"));
            }
            // Keep only one native object and activation token per category.
            // Invalidate before replacement; no action captures peer information.
            self.active.retain(|active|{
                if active.request.notice==request.notice{active.hide();false}else{true}
            });
            let expires=Instant::now()+ttl;
            if shutdown.load(Ordering::Acquire)||!valid_action(&request,&generation,&review,&invitation){
                return Err(std::io::Error::other("notification withdrawn before submission"));
            }
            let token=if portable&&request.notice!=Notice::Test{
                let handler=TypedEventHandler::<ToastNotification,IInspectable>::new(move|_,_|{
                    if Instant::now()<expires&&!shutdown.load(Ordering::Acquire)&&valid_action(&request,&generation,&review,&invitation){
                        if let Some(route)=navigation(request.notice,"open"){let _=actions.try_send((request,route));}
                    }
                    Ok(())
                });
                Some(toast.Activated(&handler).map_err(fail)?)
            }else{None};
            let cold=!portable&&request.notice==Notice::Finished;
            let active=Active{request,toast,notifier,token,expires,cold};
            active.notifier.Show(&active.toast).map_err(fail)?;
            self.active.push(active);
            Ok(())
        }
    }
}
#[cfg(windows)]
use windows_delivery::WindowsDelivery;

#[cfg(any(unix,test))]
fn wait_bounded<F:std::future::Future>(future:F,deadline:Instant,valid:impl Fn()->bool)->Option<F::Output>{
    use std::task::{Context,Poll,Wake,Waker};
    struct ThreadWake(thread::Thread);
    impl Wake for ThreadWake{fn wake(self:Arc<Self>){self.0.unpark();}fn wake_by_ref(self:&Arc<Self>){self.0.unpark();}}
    let wake=Waker::from(Arc::new(ThreadWake(thread::current())));
    let mut cx=Context::from_waker(&wake);
    let mut future=std::pin::pin!(future);
    while Instant::now()<deadline&&valid(){
        if let Poll::Ready(value)=future.as_mut().poll(&mut cx){return Some(value);}
        thread::park_timeout(deadline.saturating_duration_since(Instant::now()).min(Duration::from_millis(250)));
    }
    None
}
#[cfg(target_os="macos")]
mod mac_delivery{
    use super::*;
    use mac_usernotifications::{Notification,Action,blocking};
    struct Active{request:Request,id:String,cancel:Arc<AtomicBool>,expires:Instant}
    impl Active{
        fn stop(&self,hide:bool){
            self.cancel.store(true,Ordering::Release);
            if hide{blocking::cancel_pending(&self.id);blocking::close_delivered(&self.id);}
        }
    }
    pub(super) struct MacDelivery{active:Vec<Active>}
    impl MacDelivery{
        pub(super) fn new()->Self{Self{active:Vec::with_capacity(4)}}
        pub(super) fn prune(&mut self,generation:&AtomicU64,review:&AtomicU64,invitation:&AtomicU64){
            self.active.retain(|item|{
                let keep=Instant::now()<item.expires&&valid_action(&item.request,generation,review,invitation);
                if !keep{item.stop(true);}
                keep
            });
        }
        pub(super) fn finish(&mut self,generation:&AtomicU64){
            for item in self.active.drain(..){
                item.stop(item.request.notice!=Notice::Finished||item.request.generation!=generation.load(Ordering::Acquire));
            }
        }
        pub(super) fn show(&mut self,request:Request,actions:SyncSender<(Request,Navigation)>,generation:Arc<AtomicU64>,
            review:Arc<AtomicU64>,invitation:Arc<AtomicU64>,shutdown:Arc<AtomicBool>)->std::io::Result<()>{
            let exe=std::env::current_exe()?;
            if !exe.ancestors().any(|p|p.extension().is_some_and(|v|v=="app")){
                return Err(std::io::Error::other("macOS application bundle required"));
            }
            if !objc2::rc::autoreleasepool(|_|objc2_foundation::NSBundle::mainBundle().bundleIdentifier()
                .is_some_and(|id|id.to_string()=="com.sharecraft.desktop")){
                return Err(std::io::Error::other("unexpected macOS notification bundle identity"));
            }
            mac_usernotifications::check_bundle().map_err(|_|std::io::Error::other("macOS notification bundle identity unavailable"))?;
            let valid=||!shutdown.load(Ordering::Acquire)&&valid_action(&request,&generation,&review,&invitation);
            if !matches!(wait_bounded(mac_usernotifications::request_auth(),Instant::now()+Duration::from_secs(30),&valid),Some(Ok(true))){
                return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied,"macOS notification authorization unavailable"));
            }
            self.active.retain(|item|{
                if item.request.notice==request.notice{item.stop(true);false}else{true}
            });
            if !valid(){return Err(std::io::Error::other("notification withdrawn"));}
            let (title,body)=request.notice.text();
            let ttl=toast_ttl(request.notice);
            let mut id_bytes=[0u8;16];
            rand_core::RngCore::try_fill_bytes(&mut rand_core::OsRng,&mut id_bytes)
                .map_err(|_|std::io::Error::other("notification identifier unavailable"))?;
            let id=format!("sharecraft-{}",id_bytes.iter().map(|b|format!("{b:02x}")).collect::<String>());
            let mut notification=Notification::new().id(&id).title(title).message(body).thread_id("sharecraft").timeout(ttl);
            if request.notice!=Notice::Test{notification=notification.action(Action::button("open","Open ShareCraft"));}
            // Unique random identifiers prevent a stale callback
            // or timeout from closing a later notification of the same kind.
            let Some(handle)=wait_bounded(notification.send(),Instant::now()+Duration::from_secs(10),&valid).and_then(Result::ok)else{
                blocking::cancel_pending(&id);blocking::close_delivered(&id);
                return Err(std::io::Error::other("native notification submission failed"));
            };
            let expires=Instant::now()+ttl;
            let cancel=Arc::new(AtomicBool::new(false));let waiter_cancel=cancel.clone();
            if request.notice!=Notice::Test{
                let waiter_id=id.clone();
                let _=thread::Builder::new().name("mac-notification-action".into()).spawn(move||{
                    let result=wait_bounded(handle.response(),expires,||!waiter_cancel.load(Ordering::Acquire)&&!shutdown.load(Ordering::Acquire)
                        &&valid_action(&request,&generation,&review,&invitation));
                    if let Some(Ok(response))=result{
                        if response.notification_id==waiter_id&&Instant::now()<expires&&!waiter_cancel.load(Ordering::Acquire)&&!shutdown.load(Ordering::Acquire)
                            &&valid_action(&request,&generation,&review,&invitation){
                            let action=if response.is_default_action(){"default"}else{response.action_identifier.as_str()};
                            if let Some(route)=navigation(request.notice,action){let _=actions.try_send((request,route));}
                        }
                    }
                });
            }
            self.active.push(Active{request,id,cancel,expires});Ok(())
        }
    }
}
#[cfg(target_os="macos")]
use mac_delivery::MacDelivery;
#[cfg(all(unix,not(target_os="macos")))]
pub mod unix_result;
#[cfg(all(unix,not(target_os="macos")))]
fn notification(notice:Notice,interactive:bool)->notify_rust::Notification{
    let (summary,body)=notice.text();
    let mut notification=notify_rust::Notification::new();
    notification.summary(summary).body(body);
    if interactive{notification.action("default","Open ShareCraft").action("open","Open ShareCraft");}
    #[cfg(all(unix,not(target_os="macos")))]{
        notification.appname("ShareCraft")
            .timeout(notify_rust::Timeout::Milliseconds(toast_ttl(notice).as_millis() as u32));
    }
    notification
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn stalled_action_future_releases_waiter_on_expiry_or_opt_out(){
        let start=Instant::now();
        assert!(wait_bounded(std::future::pending::<()>(),start+Duration::from_millis(10),||true).is_none());
        assert!(start.elapsed()<Duration::from_secs(2));
        assert!(wait_bounded(std::future::pending::<()>(),Instant::now()+Duration::from_secs(30),||false).is_none());
        assert_eq!(wait_bounded(std::future::ready(42),Instant::now()+Duration::from_secs(1),||true),Some(42));
    }
    #[test]fn old_submission_cannot_set_current_opt_in_status(){
        assert_eq!(current_status(status_value(1,1),1),1);
        assert_eq!(current_status(status_value(1,2),3),0);
        assert_eq!(current_status(status_value(3,2),3),2);
    }
    #[test]fn only_review_and_terminal_events(){
        assert_eq!(notice_for(Phase::Verify),Some(Notice::Review));
        assert_eq!(notice_for(Phase::AwaitingApproval),Some(Notice::Review));
        for phase in [Phase::Completed,Phase::Failed,Phase::Cancelled,Phase::Declined]{assert_eq!(notice_for(phase),Some(Notice::Finished));}
        for phase in [Phase::Connecting,Phase::Handshake,Phase::AwaitingPeer,Phase::Transferring]{assert_eq!(notice_for(phase),None);}
    }
    #[test]fn categories_filter_independently(){
        let mut n=Notifier::new(true);
        n.categories(false,true);n.observe(Phase::AwaitingApproval);n.observe(Phase::Completed);
        assert!(!n.review&&n.finished);
        n.categories(true,false);n.observe(Phase::Verify);n.observe(Phase::Failed);
        assert!(n.review&&!n.finished);
        n.categories(false,false);assert!(!n.review&&!n.finished);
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
    #[test]fn navigation_only_accepts_open_and_current_generation(){
        assert_eq!(navigation(Notice::Review,"open"),Some(Navigation::Review));
        assert_eq!(navigation(Notice::Invitation,"default"),Some(Navigation::Devices));
        assert_eq!(navigation(Notice::Finished,"open"),Some(Navigation::Transfers));
        assert_eq!(navigation(Notice::Review,"__closed"),None);
        assert_eq!(navigation(Notice::Review,"approve"),None);
        assert_eq!(navigation(Notice::Test,"open"),None);
        let generation=AtomicU64::new(1);let review=AtomicU64::new(0);let invitation=AtomicU64::new(0);
        let request=Request{notice:Notice::Review,generation:1,epoch:0};
        assert!(valid_action(&request,&generation,&review,&invitation));
        review.store(1,Ordering::Release);assert!(!valid_action(&request,&generation,&review,&invitation));
        review.store(0,Ordering::Release);generation.store(3,Ordering::Release);
        assert!(!valid_action(&request,&generation,&review,&invitation));
        let waiting=Arc::new(AtomicBool::new(true));drop(WaitSlot(waiting.clone()));assert!(!waiting.load(Ordering::Acquire));
    }
    #[test]fn portable_cold_activation_is_a_fixed_result_only_uri(){
        let xml=portable_result_xml();
        assert_eq!(xml.matches(crate::launch_args::PORTABLE_NOTIFICATION_URI).count(),2);
        assert!(!xml.contains("protocolActivationTargetApplicationPfn"));
        assert!(!xml.contains("approve")&&!xml.contains("decline"));
    }
    #[test]fn portable_toast_has_only_local_navigation_and_bounded_expiration(){
        for notice in [Notice::Review,Notice::Invitation,Notice::Finished,Notice::Test]{
            let xml=portable_toast_xml(notice);
            assert!(xml.contains("activationType=\"foreground\""));
            assert!(!xml.contains("protocol")&&!xml.contains("approve")&&!xml.contains("decline"));
            assert_eq!(xml.contains("<actions>"),notice!=Notice::Test);
            assert!(toast_ttl(notice)<=Duration::from_secs(600));
        }
    }
    #[test]fn windows_protocol_toast_is_generic_and_package_bound(){
        let aumid="ShareCraft.Desktop_abc123!ShareCraft";
        for notice in [Notice::Review,Notice::Invitation,Notice::Finished,Notice::Test]{
            let xml=toast_xml(notice,aumid).unwrap();
            assert_eq!(xml.matches(crate::launch_args::NOTIFICATION_URI).count(),2);
            assert_eq!(xml.matches("protocolActivationTargetApplicationPfn=\"ShareCraft.Desktop_abc123\"").count(),2);
            assert!(!xml.contains("approve")&&!xml.contains("decline"));
        }
        for bad in ["Other.App_abc!ShareCraft","ShareCraft.Desktop_abc!Other","ShareCraft.Desktop_\"x!ShareCraft"]{assert!(toast_xml(Notice::Review,bad).is_none());}
    }
    #[test]fn messages_are_fixed_and_generic(){
        assert_eq!(Notice::Review.text().1,"Open ShareCraft to review a pending transfer.");
        assert_eq!(Notice::Invitation.text().1,"Open Devices to review an incoming remote invitation.");
        assert_eq!(Notice::Finished.text().1,"Open Transfers to review the result.");
    }
}
