//! Owns the TCP listener, discovery responder and transfer manager independently of GPUI.
use k256::ecdsa::SigningKey;
use sharecraft::diagnostics::{self,Event};
use sharecraft::{discovery, identity, identity_store, manager::Manager, state::{self,History,Settings}};
use std::{fs,io,net::{SocketAddr,TcpListener},path::PathBuf,sync::{Arc,atomic::{AtomicBool,Ordering}},thread,time::Duration};
use zeroize::Zeroizing;

pub struct Runtime {
    pub manager:Manager,
    pub settings:Settings,
    pub settings_path:PathBuf,
    pub root:PathBuf,
    pub history:Option<History>,
    pub listen:SocketAddr,
    pub discovery_status:String,
    pub persistent_identity:bool,
    pub key:Arc<SigningKey>,
    stop:Arc<AtomicBool>,
    listener:Option<thread::JoinHandle<()>>,
    _responder:Option<discovery::Responder>,
}
impl Runtime {
    pub fn start()->io::Result<Self>{
        diagnostics::record(Event::DesktopStarting);
        let result=Self::start_inner();
        diagnostics::record(if result.is_ok(){Event::DesktopStarted}else{Event::DesktopStartFailed});
        result
    }
    fn start_inner()->io::Result<Self>{
        let config=state::config_root()?;
        let settings_path=config.join("settings.json");
        let settings=Settings::load(&settings_path)?;
        let root=fs::canonicalize(settings.download_dir.as_ref().ok_or_else(||io::Error::other("Configure an existing private download directory with sharecraft settings download DIR"))?)?;
        if !root.is_dir(){return Err(io::Error::other("download root is not a directory"));}
        let id_path=identity_store::default_path()?;
        let (key,persistent_identity)=match fs::symlink_metadata(&id_path){
            Ok(_)=>{
                let pass=Zeroizing::new(rpassword::prompt_password("ShareCraft device identity passphrase: ")?);
                (identity_store::load(&id_path,pass.as_bytes())?,true)
            }
            Err(e) if e.kind()==io::ErrorKind::NotFound&&std::env::var_os("SHARECRAFT_IDENTITY").is_none()=>(identity(),false),
            Err(e)=>return Err(e),
        };
        let history=if settings.retain_history{Some(History::open(config.join("history.json"))?)}else{None};
        let mut manager=Manager::new(key.clone(),settings.device_name.clone())?;
        if let Some(h)=history.clone(){manager=manager.with_history(h);}
        let listener=TcpListener::bind(settings.listen)?;
        listener.set_nonblocking(true)?;
        let listen=listener.local_addr()?;
        let (responder,discovery_status)=if settings.discoverable{
            match discovery::start_responder(&key,&settings.device_name,listen.port()){
                Ok(r)=>(Some(r),"Visible on LAN".into()),
                Err(e)=>{eprintln!("Discovery startup failed: {}",e.kind());(None,"Discovery unavailable; direct IP works".into())}
            }
        }else{(None,"Hidden; direct IP works".into())};
        let stop=Arc::new(AtomicBool::new(false));
        let flag=stop.clone();
        let worker_manager=manager.clone();
        let worker_root=root.clone();
        let worker=thread::Builder::new().name("desktop-receiver".into()).spawn(move||{
            while !flag.load(Ordering::Acquire){
                for _ in 0..8{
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
        Ok(Self{manager,settings,settings_path,root,history,listen,discovery_status,persistent_identity,key:Arc::new(key),stop,listener:Some(worker),_responder:responder})
    }
    pub fn receiver_running(&self)->bool{!self.stop.load(Ordering::Acquire)}
    pub fn save_settings(&mut self,settings:Settings)->io::Result<()>{
        let result=settings.save(&self.settings_path);
        diagnostics::record(if result.is_ok(){Event::SettingsSaved}else{Event::SettingsFailed});
        result?;self.settings=settings;Ok(())
    }
}
impl Drop for Runtime {
    fn drop(&mut self){
        self.stop.store(true,Ordering::Release);
        if let Some(worker)=self.listener.take(){let _=worker.join();}
        self._responder.take();
        self.manager.cancel_all();
        diagnostics::record(Event::DesktopStopped);
        // No unbounded GUI-thread wait; abandoned .partial batches remain recoverable.
    }
}
