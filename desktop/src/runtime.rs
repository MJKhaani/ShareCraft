//! Owns the TCP listener, discovery responder and transfer manager independently of GPUI.
use k256::ecdsa::SigningKey;
use sharecraft::diagnostics::{self,Event};
use sharecraft::{discovery, manager::Manager, state::{self,History,Settings}};
use std::{fs,io,net::{SocketAddr,TcpListener},path::PathBuf,sync::{Arc,atomic::{AtomicBool,Ordering}},thread,time::Duration};

pub struct Runtime {
    pub manager:Manager,
    pub settings:Settings,
    pub settings_path:PathBuf,
    started_settings:Settings,
    pub root:PathBuf,
    pub history:Option<History>,
    pub listen:SocketAddr,
    pub discovery_status:String,
    pub persistent_identity:bool,
    pub unlock_credential_slot:Option<String>,
    pub key:Arc<SigningKey>,
    stop:Arc<AtomicBool>,
    listener:Option<thread::JoinHandle<()>>,
    _responder:Option<discovery::Responder>,
    receiver_name:String,receiver_discoverable:bool,
}
impl Runtime {
    pub fn start(key:SigningKey,persistent_identity:bool)->io::Result<Self>{
        diagnostics::record(Event::DesktopStarting);
        let result=Self::start_inner(key,persistent_identity);
        diagnostics::record(if result.is_ok(){Event::DesktopStarted}else{Event::DesktopStartFailed});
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
        let (listen,responder,discovery_status,stop,worker)=start_receiver(settings.listen,&key,&settings.device_name,settings.discoverable,&manager,&root)?;
        let receiver_name=settings.device_name.clone();let receiver_discoverable=settings.discoverable;
        Ok(Self{manager,started_settings:settings.clone(),settings,settings_path,root,history,listen,discovery_status,persistent_identity,unlock_credential_slot:None,key:Arc::new(key),stop,listener:Some(worker),_responder:responder,receiver_name,receiver_discoverable})
    }
    pub fn set_visibility(&mut self,enabled:bool)->io::Result<()>{
        let mut next=self.settings.clone();next.discoverable=enabled;
        let responder=if enabled&&self.receiver_running()&&self._responder.is_none(){
            Some(discovery::start_responder(&self.key,&self.receiver_name,self.listen.port())?)
        }else{None};
        self.save_settings(next)?;
        if let Some(r)=responder{self._responder=Some(r);}
        if !enabled{if let Some(r)=self._responder.take(){r.shutdown_async();}}
        self.receiver_discoverable=enabled;self.started_settings.discoverable=enabled;
        if self.receiver_running(){self.discovery_status=if enabled{"Visible on LAN"}else{"Hidden; direct IP works"}.into();}
        Ok(())
    }
    #[cfg(all(test,feature="layout-tests"))]
    pub fn simulate_discovery_failure(&mut self){
        assert!(self._responder.is_none());
        self.receiver_discoverable=true;
        self.discovery_status="Discovery unavailable; direct IP works".into();
    }
    pub fn sidebar_status(&self)->(&'static str,bool){
        if !self.receiver_running(){return ("LAN paused",false);}
        if !self.receiver_discoverable{return ("Hidden on LAN",false);}
        if self._responder.is_none(){return ("Direct IP only",false);}
        ("Visible on LAN",true)
    }
    pub fn receiver_running(&self)->bool{!self.stop.load(Ordering::Acquire)}
    /// Stop new LAN admissions and discovery; existing jobs retain their manager.
    pub fn pause_receiver(&mut self){
        self.stop.store(true,Ordering::Release);
        if let Some(responder)=self._responder.take(){responder.shutdown_async();}
        drop(self.listener.take());
        self.discovery_status="LAN receiver paused; discovery stopped".into();
    }
    /// Resume the original effective listener configuration. No settings mutation.
    pub fn resume_receiver(&mut self)->io::Result<()>{
        if self.receiver_running(){return Ok(());}
        self.pause_receiver();
        let (listen,responder,status,stop,worker)=start_receiver(self.listen,&self.key,&self.receiver_name,self.receiver_discoverable,&self.manager,&self.root)?;
        self.listen=listen;self._responder=responder;self.discovery_status=status;self.stop=stop;self.listener=Some(worker);
        Ok(())
    }
    pub fn reap_failed_receiver(&mut self){
        if !self.receiver_running()&&self.listener.is_some(){self.pause_receiver();self.discovery_status="LAN receiver stopped after failure; resume to retry".into();}
    }
    pub fn pending_service_changes(&self)->Vec<&'static str>{
        service_changes(&self.started_settings,&self.settings)
    }
    pub fn restore_service_settings(&mut self)->io::Result<()>{
        let mut next=self.settings.clone();
        next.device_name=self.started_settings.device_name.clone();
        next.listen=self.started_settings.listen;
        next.discoverable=self.started_settings.discoverable;
        next.download_dir=self.started_settings.download_dir.clone();
        next.retain_history=self.started_settings.retain_history;
        self.save_settings(next)
    }
    pub fn save_settings(&mut self,settings:Settings)->io::Result<()>{
        let result=settings.save(&self.settings_path);
        diagnostics::record(if result.is_ok(){Event::SettingsSaved}else{Event::SettingsFailed});
        result?;self.settings=settings;Ok(())
    }
}
impl Drop for Runtime {
    fn drop(&mut self){
        self.pause_receiver();
        self.manager.cancel_all();
        diagnostics::record(Event::DesktopStopped);
        // No unbounded GUI-thread wait; abandoned .partial batches remain recoverable.
    }
}

fn service_changes(active:&Settings,saved:&Settings)->Vec<&'static str>{
    let mut changes=Vec::new();
    if active.device_name!=saved.device_name{changes.push("device name");}
    if active.listen!=saved.listen{changes.push("listener address");}
    if active.discoverable!=saved.discoverable{changes.push("LAN visibility");}
    if active.download_dir!=saved.download_dir{changes.push("receive directory");}
    if active.retain_history!=saved.retain_history{changes.push("history retention");}
    changes
}
type ReceiverParts=(SocketAddr,Option<discovery::Responder>,String,Arc<AtomicBool>,thread::JoinHandle<()>);
fn start_receiver(address:SocketAddr,key:&SigningKey,name:&str,discoverable:bool,manager:&Manager,root:&std::path::Path)->io::Result<ReceiverParts>{
        let listener=TcpListener::bind(address)?;
        listener.set_nonblocking(true)?;
        let listen=listener.local_addr()?;
        let (responder,discovery_status)=if discoverable{
            match discovery::start_responder(key,name,listen.port()){
                Ok(r)=>(Some(r),"Visible on LAN".into()),
                Err(e)=>{eprintln!("Discovery startup failed: {}",e.kind());(None,"Discovery unavailable; direct IP works".into())}
            }
        }else{(None,"Hidden; direct IP works".into())};
        let stop=Arc::new(AtomicBool::new(false));
        let flag=stop.clone();
        let worker_manager=manager.clone();
        let worker_root=root.to_path_buf();
        let worker=thread::Builder::new().name("desktop-receiver".into()).spawn(move||{
            while !flag.load(Ordering::Acquire){
                for _ in 0..8{
                    if flag.load(Ordering::Acquire){break;}
                    match listener.accept(){
                        Ok((socket,_))=>{let _=worker_manager.receive(socket,worker_root.clone());}
                        Err(e) if e.kind()==io::ErrorKind::WouldBlock=>break,
                        Err(e) if e.kind()==io::ErrorKind::Interrupted=>continue,
                        Err(e)=>{eprintln!("Receiver stopped: {}",e.kind());diagnostics::record(Event::ReceiverFailed);flag.store(true,Ordering::Release);break;}
                    }
                }
                thread::sleep(Duration::from_millis(25));
            }
        })?;
        Ok((listen,responder,discovery_status,stop,worker))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn only_service_changes_need_restart(){
        let active=Settings::default();let mut saved=active.clone();
        saved.dark_theme=false;saved.native_notifications=true;saved.auto_refresh_devices=true;
        assert!(service_changes(&active,&saved).is_empty());
        saved.device_name="New".into();saved.retain_history=true;
        assert_eq!(service_changes(&active,&saved),vec!["device name","history retention"]);
    }
    #[test]fn listener_can_stop_and_rebind_without_replacing_manager(){
        let key=sharecraft::identity();let manager=Manager::new(key.clone(),"test".into()).unwrap();
        let dir=tempfile::tempdir().unwrap();
        let (addr,responder,_,stop,worker)=start_receiver("127.0.0.1:0".parse().unwrap(),&key,"test",false,&manager,dir.path()).unwrap();
        assert!(responder.is_none());
        stop.store(true,Ordering::Release);worker.join().unwrap();
        let (again,_,_,stop,worker)=start_receiver(addr,&key,"test",false,&manager,dir.path()).unwrap();
        assert_eq!(again,addr);stop.store(true,Ordering::Release);worker.join().unwrap();
        assert!(manager.snapshots().is_empty());
    }
}
