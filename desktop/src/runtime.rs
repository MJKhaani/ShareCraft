//! Owns the TCP listener, discovery responder and transfer manager independently of GPUI.
use k256::ecdsa::SigningKey;
use sharecraft::diagnostics::{self,Event,Operation};
use sharecraft::{discovery, manager::Manager, state::{self,History,Settings}};
use std::{fs,io,net::{SocketAddr,TcpListener},path::PathBuf,sync::{Arc,Mutex,atomic::{AtomicBool,Ordering}},thread,time::Duration};

use super::peer_photo::{Publisher,Shared,Router};
#[path="profile_save.rs"]
mod profile_save;
#[path="directory.rs"]
mod directory;
pub struct Runtime {
    pub directory:directory::DirectoryClient,
    profile_save:profile_save::ProfileSave,
    picture:Publisher,
    pub manager:Manager,
    pub settings:Settings,
    pub settings_path:PathBuf,
    socket:Option<Arc<Mutex<TcpListener>>>,
    pub root:PathBuf,
    pub history:Option<History>,
    pub listen:SocketAddr,
    pub discovery_status:String,
    pub persistent_identity:bool,
    pub unlock_credential_slot:Option<String>,
    pub key:Arc<SigningKey>,
    stop:Arc<AtomicBool>,
    listener:Option<thread::JoinHandle<()>>,
    discovery_retry:std::time::Instant,
    _responder:Option<discovery::Responder>,
    receive_root:Arc<Mutex<PathBuf>>,receiver_discoverable:bool,
}
impl Runtime {
    pub fn start(key:SigningKey,persistent_identity:bool)->io::Result<Self>{
        diagnostics::record(Event::DesktopStarting);
        let result=Self::start_inner(key,persistent_identity);
        match &result{Ok(_)=>diagnostics::record(Event::DesktopStarted),Err(e)=>diagnostics::failure(Operation::Startup,e)}
        result
    }
    fn start_inner(key:SigningKey,persistent_identity:bool)->io::Result<Self>{
        let config=state::config_root()?;
        let settings_path=config.join("settings.json");
        let settings=Settings::load(&settings_path)?;
        let root=fs::canonicalize(settings.download_dir.as_ref().ok_or_else(||io::Error::other("Configure an existing private download directory with sharecraft settings download DIR"))?)?;
        if !root.is_dir(){return Err(io::Error::other("download root is not a directory"));}
        let history=if settings.retain_history{Some(History::open(config.join("history.json"))?)}else{None};
        let mut manager=Manager::new(key.clone(),settings.device_name.clone())?.with_lan_approval_only();
        if let Some(h)=history.clone(){manager=manager.with_history(h);}
        let receive_root=Arc::new(Mutex::new(root.clone()));
        let mut picture=Publisher::default();
        picture.select(&settings);
        picture.refresh();
        let (listen,responder,discovery_status,stop,worker,socket)=start_receiver(settings.listen,&key,&settings.device_name,settings.discoverable,&manager,&receive_root,picture.shared.clone())?;
        picture.publish(settings.share_avatar,responder.as_ref());
        let receiver_discoverable=settings.discoverable;
        Ok(Self{directory:Default::default(),profile_save:Default::default(),picture,discovery_retry:std::time::Instant::now()+Duration::from_secs(10),manager,socket:Some(socket),settings,settings_path,root,history,listen,discovery_status,persistent_identity,unlock_credential_slot:None,key:Arc::new(key),stop,listener:Some(worker),_responder:responder,receive_root,receiver_discoverable})
    }
    fn publish_picture(&self){
        self.picture.publish(self.settings.discoverable&&self.settings.share_avatar,self._responder.as_ref());
    }
    pub fn set_visibility(&mut self,enabled:bool)->io::Result<()>{
        let mut next=self.settings.clone();next.discoverable=enabled;
        let responder=if enabled&&self.receiver_running()&&self._responder.is_none(){
            Some(discovery::start_desktop_responder(&self.key,&self.settings.device_name,self.listen.port())?)
        }else{None};
        self.save_settings(next)?;
        if let Some(r)=responder{self._responder=Some(r);}
        if !enabled{if let Some(r)=self._responder.take(){r.shutdown_async();}}
        self.receiver_discoverable=enabled;
        self.publish_picture();
        if self.receiver_running(){self.discovery_status=if enabled{"Visible on LAN"}else{"Hidden; direct IP works"}.into();}
        Ok(())
    }
    #[cfg(all(test,feature="layout-tests"))]
    pub fn simulate_discovery_failure(&mut self){
        assert!(self._responder.is_none());
        self.receiver_discoverable=true;
        self.discovery_status="Discovery unavailable; direct IP works".into();
    }
    pub fn scan_advertisement(&self)->Option<discovery::ScanAdvertisement>{
        self._responder.as_ref()?.scan_advertisement()
    }
    pub fn take_observed(&self)->Vec<discovery::Peer>{
        self._responder.as_ref().map(discovery::Responder::take_observed).unwrap_or_default()
    }
    pub fn discovery_check(&self)->String{
        let label=format!("Discovery UDP {}",sharecraft::PORT);
        if !self.receiver_running(){return format!("Paused · {label}");}
        if !self.receiver_discoverable{return format!("Hidden · {label} disabled");}
        let Some(r)=&self._responder else{return format!("Failed · {label} unavailable. Retrying.");};
        super::health::listener_status(r.online(),r.bind_error.as_ref())
    }
    pub fn sidebar_status(&self)->(&'static str,bool){
        if !self.receiver_running(){return ("LAN paused",false);}
        if !self.receiver_discoverable{return ("Hidden on LAN",false);}
        if self._responder.is_none(){return ("Direct IP only",false);}
        if !self._responder.as_ref().is_some_and(discovery::Responder::online){return ("Waiting for LAN",false);}
        if self._responder.as_ref().is_some_and(|r|r.outbound_only){return ("Announcing only",true);}
        ("Visible on LAN",true)
    }
    pub fn receiver_running(&self)->bool{!self.stop.load(Ordering::Acquire)}
    /// Stop new LAN admissions and discovery; existing jobs retain their manager.
    pub fn pause_receiver(&mut self){
        if self.receiver_running(){diagnostics::record(Event::ReceiverPaused);}
        self.stop.store(true,Ordering::Release);
        if let Some(responder)=self._responder.take(){responder.shutdown_async();}
        self.publish_picture();
        drop(self.listener.take());self.socket=None;
        self.discovery_status="LAN receiver paused; discovery stopped".into();
    }
    /// Resume the original effective listener configuration. No settings mutation.
    pub fn resume_receiver(&mut self)->io::Result<()>{
        if self.receiver_running(){return Ok(());}
        self.pause_receiver();
        let (listen,responder,status,stop,worker,socket)=start_receiver(self.listen,&self.key,&self.settings.device_name,self.receiver_discoverable,&self.manager,&self.receive_root,self.picture.shared.clone())?;
        self.listen=listen;self._responder=responder;self.discovery_status=status;self.stop=stop;self.listener=Some(worker);self.socket=Some(socket);self.publish_picture();diagnostics::record(Event::ReceiverResumed);
        Ok(())
    }
    pub fn reap_failed_receiver(&mut self){
        if self.picture.refresh(){self.publish_picture();}
        if self._responder.as_ref().is_some_and(discovery::Responder::stopped){
            self._responder.take();
            self.publish_picture();
            self.discovery_status="Discovery stopped. Retrying…".into();
        }
        if let Some(r)=&self._responder{
            let status=if r.outbound_only{
                if r.online(){"Sending announcements · UDP 52637 unavailable"}else{"UDP 52637 unavailable · check LAN permissions"}
            }else if r.online(){"Visible on LAN"}else{"Waiting for a LAN interface"};
            if self.discovery_status!=status{self.discovery_status=status.into();}
        }
        let now=std::time::Instant::now();
        if self.receiver_running()&&self.receiver_discoverable&&self._responder.is_none()&&now>=self.discovery_retry{
            self.discovery_retry=now+Duration::from_secs(10);
            match discovery::start_desktop_responder(&self.key,&self.settings.device_name,self.listen.port()){
                Ok(r)=>{self._responder=Some(r);self.publish_picture();self.discovery_status="Visible on LAN".into();}
                Err(e)=>diagnostics::failure(Operation::Discovery,&e),
            }
        }
        if !self.receiver_running()&&self.listener.is_some(){self.pause_receiver();self.discovery_status="LAN receiver stopped after failure; resume to retry".into();}
    }
    pub fn save_settings(&mut self,settings:Settings)->io::Result<()>{
        let history=if settings.retain_history&&!self.settings.retain_history{
            Some(History::open(self.settings_path.with_file_name("history.json"))?)
        }else{None};
        // Bind before publishing the change. Keep the old socket on any failure.
        let replacement=if settings.listen!=self.settings.listen{
            let socket=TcpListener::bind(settings.listen).inspect_err(|e|diagnostics::failure(Operation::Listener,e))?;
            socket.set_nonblocking(true)?;
            Some(socket)
        }else{None};
        self.flush_profile()?;
        let result=settings.save(&self.settings_path);
        result.inspect_err(|e|diagnostics::failure(Operation::SaveSettings,e))?;
        super::platform_log::configure(&settings);
        diagnostics::record(Event::SettingsSaved);
        if settings.device_name!=self.settings.device_name{
            self.manager.set_device_name(&settings.device_name)?;
        }
        if let Some(socket)=replacement{
            if let Some(active)=&self.socket{*active.lock().unwrap()=socket;}
            self.listen=settings.listen;
        }
        if (settings.device_name!=self.settings.device_name||settings.listen!=self.settings.listen)&&let Some(r)=&self._responder{
            r.update_advertisement(&settings.device_name,self.listen.port())?;
        }
        if settings.retain_history!=self.settings.retain_history{
            self.manager.set_history(history.clone());
            self.history=history;
        }
        if settings.download_dir!=self.settings.download_dir&&let Some(root)=&settings.download_dir{
            self.root=root.clone();
            *self.receive_root.lock().unwrap()=root.clone();
        }
        let changed=!self.settings.same_photo(&settings);
        let publish=changed||settings.share_avatar!=self.settings.share_avatar||settings.discoverable!=self.settings.discoverable;
        if changed{self.picture.select(&settings);}
        self.settings=settings;
        if publish{self.publish_picture();}
        Ok(())
    }
}
impl Drop for Runtime {
    fn drop(&mut self){
        self.pause_receiver();
        let _=self.flush_profile();
        self.manager.cancel_all();
        diagnostics::record(Event::DesktopStopped);
        // No unbounded GUI-thread wait; abandoned .partial batches remain recoverable.
    }
}

type ReceiverParts=(SocketAddr,Option<discovery::Responder>,String,Arc<AtomicBool>,thread::JoinHandle<()>,Arc<Mutex<TcpListener>>);
fn start_receiver(address:SocketAddr,key:&SigningKey,name:&str,discoverable:bool,manager:&Manager,root:&Arc<Mutex<PathBuf>>,picture:Shared)->io::Result<ReceiverParts>{
        let listener=TcpListener::bind(address)?;
        listener.set_nonblocking(true)?;
        let listen=listener.local_addr()?;
        let (responder,discovery_status)=if discoverable{
            match discovery::start_desktop_responder(key,name,listen.port()){
                Ok(r)=>(Some(r),"Visible on LAN".into()),
                Err(e)=>{diagnostics::failure(Operation::Discovery,&e);eprintln!("Discovery startup failed: {}",e.kind());(None,"Discovery unavailable; direct IP works".into())}
            }
        }else{(None,"Hidden; direct IP works".into())};
        let stop=Arc::new(AtomicBool::new(false));
        let flag=stop.clone();
        let worker_manager=manager.clone();
        let key=key.clone();
        let mut router=Router::default();
        let worker_root=root.clone();
        let socket=Arc::new(Mutex::new(listener));
        let incoming=socket.clone();
        let worker=thread::Builder::new().name("desktop-receiver".into()).spawn(move||{
            while !flag.load(Ordering::Acquire){
                for _ in 0..8{
                    if flag.load(Ordering::Acquire){break;}
                    let accepted=incoming.lock().unwrap().accept();
                    match accepted{
                        Ok((socket,_))=>router.push(socket),
                        Err(e) if e.kind()==io::ErrorKind::WouldBlock=>break,
                        Err(e) if e.kind()==io::ErrorKind::Interrupted=>continue,
                        Err(e)=>{eprintln!("Receiver stopped: {}",e.kind());diagnostics::failure(Operation::Listener,&e);flag.store(true,Ordering::Release);break;}
                    }
                }
                router.poll(&key,&picture,&flag,|socket|{
                    let _=worker_manager.receive(socket,worker_root.lock().unwrap().clone());
                });
                thread::sleep(Duration::from_millis(25));
            }
        })?;
        Ok((listen,responder,discovery_status,stop,worker,socket))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn listener_can_stop_and_rebind_without_replacing_manager(){
        let key=sharecraft::identity();let manager=Manager::new(key.clone(),"test".into()).unwrap();
        let dir=tempfile::tempdir().unwrap();
        let (addr,responder,_,stop,worker,socket)=start_receiver("127.0.0.1:0".parse().unwrap(),&key,"test",false,&manager,&Arc::new(Mutex::new(dir.path().to_owned())),Shared::default()).unwrap();
        assert!(responder.is_none());
        stop.store(true,Ordering::Release);worker.join().unwrap();drop(socket);
        let (again,_,_,stop,worker,socket)=start_receiver(addr,&key,"test",false,&manager,&Arc::new(Mutex::new(dir.path().to_owned())),Shared::default()).unwrap();
        assert_eq!(again,addr);stop.store(true,Ordering::Release);worker.join().unwrap();drop(socket);
        assert!(manager.snapshots().is_empty());
    }
}
