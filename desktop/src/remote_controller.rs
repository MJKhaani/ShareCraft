//! Worker-owned signaling connection. The UI never performs socket I/O.
use k256::ecdsa::SigningKey;
use sharecraft::{manager::Manager,remote_config::RemoteConfig,signaling::relay::Invitation};
use std::{io,path::PathBuf,sync::{Arc,atomic::{AtomicBool,Ordering},mpsc::{self,Receiver,SyncSender}},thread,time::Duration};
// Environment is an explicit developer-preview input; credentials are never
// written into desktop settings, logs or UI status. Partial input fails closed.
fn configured_ice(config:&RemoteConfig)->io::Result<Vec<sharecraft::webrtc_engine::IceServer>>{
    let read=|name:&str|match std::env::var(name){
        Ok(value)=>Ok(Some(value)),
        Err(std::env::VarError::NotPresent)=>Ok(None),
        Err(_)=>Err(io::Error::new(io::ErrorKind::InvalidInput,"invalid TURN environment")),
    };
    match (read("SHARECRAFT_TURN_URL")?,read("SHARECRAFT_TURN_USERNAME")?,read("SHARECRAFT_TURN_PASSWORD")?){
        (None,None,None)=>config.ice_servers(),
        (Some(url),Some(user),Some(password))=>config.ice_servers_with_turn(&url,&user,&password),
        _=>Err(io::Error::new(io::ErrorKind::InvalidInput,"incomplete TURN environment")),
    }
}
enum Command{
    Decline(Invitation),
    Accept(Invitation),
    Text{peer:String,text:String},
    Files{peer:String,paths:Vec<PathBuf>},
}
enum Event{Connected,Invitations(Vec<Invitation>),Job(u64),Failed(io::ErrorKind),Disconnected}
#[derive(Default)]
pub struct Controller{
    worker:Option<Worker>,
    pub connected:bool,
    pub invitations:Vec<Invitation>,
    pub status:String,
    busy:bool,
    pub reconnect:crate::remote_reconnect::Reconnect,
}
struct Worker{commands:SyncSender<Command>,events:Receiver<Event>,stop:Arc<AtomicBool>}
impl Drop for Worker{fn drop(&mut self){self.stop.store(true,Ordering::Release);}}
impl Controller{
    pub fn running(&self)->bool{self.worker.is_some()}
    pub fn busy(&self)->bool{self.busy}
    pub fn start(&mut self,config:RemoteConfig,key:Arc<SigningKey>,manager:Manager,root:PathBuf)->io::Result<()>{
        if self.running(){return Err(io::Error::other("disconnect first"));}
        config.validate()?;
        if !config.enabled{return Err(io::ErrorKind::PermissionDenied.into());}
        let (commands,rx)=mpsc::sync_channel(1);
        let (tx,events)=mpsc::sync_channel(8);
        let stop=Arc::new(AtomicBool::new(false));let flag=stop.clone();
        thread::Builder::new().name("desktop-signaling".into()).spawn(move||{
            let result=(||->io::Result<()>{
                // Fail before opening signaling if the explicit TURN input is incomplete.
                drop(configured_ice(&config)?);
                let mut client=config.connect(&key)?;
                if flag.load(Ordering::Acquire){return Ok(());}
                tx.try_send(Event::Connected).map_err(|_|io::ErrorKind::BrokenPipe)?;
                let mut previous=Vec::new();
                loop{
                    if flag.load(Ordering::Acquire){return Ok(());}
                    match rx.recv_timeout(Duration::from_millis(500)){
                        Ok(command)=>{
                            if flag.load(Ordering::Acquire){return Ok(());}
                            match command{
                                Command::Decline(i)=>{client.decide(&i,false)?;let invitations=client.invitations()?;tx.try_send(Event::Invitations(invitations.clone())).map_err(|_|io::ErrorKind::BrokenPipe)?;previous=invitations;},
                                Command::Accept(i)=>{
                                    let id=manager.receive_remote(client,i,root,configured_ice(&config)?)?;
                                    let _=tx.send(Event::Job(id));return Ok(());
                                }
                                Command::Text{peer,text}=>{
                                    let id=manager.send_remote_text(client,peer,text,configured_ice(&config)?)?;
                                    let _=tx.send(Event::Job(id));return Ok(());
                                }
                                Command::Files{peer,paths}=>{
                                    let id=manager.send_remote_files(client,peer,paths,configured_ice(&config)?)?;
                                    let _=tx.send(Event::Job(id));return Ok(());
                                }
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected)=>return Ok(()),
                        Err(mpsc::RecvTimeoutError::Timeout)=>{
                            let next=client.invitations()?;
                            if next!=previous{
                                tx.try_send(Event::Invitations(next.clone())).map_err(|_|io::ErrorKind::BrokenPipe)?;
                                previous=next;
                            }
                        }
                    }
                }
            })();
            let _=tx.send(match result{Ok(())=>Event::Disconnected,Err(e)=>Event::Failed(e.kind())});
        })?;
        self.worker=Some(Worker{commands,events,stop});self.connected=false;self.busy=false;
        self.status="Connecting to signaling server…".into();Ok(())
    }
    pub fn disconnect(&mut self){
        self.reconnect.disable();
        if let Some(w)=self.worker.as_ref(){w.stop.store(true,Ordering::Release);}
        self.connected=false;self.invitations.clear();self.busy=self.worker.is_some();
        self.status=(if self.busy{"Disconnecting…"}else{"Disconnected"}).into();
    }
    fn command(&mut self,cmd:Command)->io::Result<()>{
        if !self.connected||self.busy{return Err(io::ErrorKind::NotConnected.into());}
        self.worker.as_ref().ok_or(io::ErrorKind::NotConnected)?.commands.try_send(cmd).map_err(|_|io::ErrorKind::WouldBlock)?;
        self.busy=true;Ok(())
    }
    pub fn decide(&mut self,id:&str,accept:bool)->io::Result<()>{
        let i=self.invitations.iter().find(|i|i.session==id).cloned().ok_or(io::ErrorKind::InvalidInput)?;
        self.command(if accept{Command::Accept(i)}else{Command::Decline(i)})
    }
    pub fn text(&mut self,peer:String,text:String)->io::Result<()>{
        if !sharecraft::state::key_ok(&peer)||text.is_empty()||text.len()>65536{return Err(io::ErrorKind::InvalidInput.into());}
        self.command(Command::Text{peer,text})
    }
    pub fn files(&mut self,peer:String,paths:Vec<PathBuf>)->io::Result<()>{
        if !sharecraft::state::key_ok(&peer)||paths.is_empty()||paths.len()>1024{return Err(io::ErrorKind::InvalidInput.into());}
        self.command(Command::Files{peer,paths})
    }
    /// Returns job ID on handoff. Reconnect only when the caller observes completion.
    pub fn poll(&mut self)->Option<u64>{
        let mut job=None;let mut ended=false;
        if let Some(w)=self.worker.as_ref(){
            loop{
                match w.events.try_recv(){
                    Ok(Event::Connected)=>{if !w.stop.load(Ordering::Acquire){self.connected=true;self.reconnect.connected();self.status="Connected · listening for invitations".into();}},
                    Ok(Event::Invitations(list))=>{if !w.stop.load(Ordering::Acquire){self.invitations=list;self.busy=false;}},
                    Ok(Event::Job(id))=>{job=Some(id);self.status=format!("Signaling connection handed to transfer #{id}. Listening resumes after completion if enabled.");self.reconnect.handoff();ended=true;},
                    Ok(Event::Failed(kind))=>{self.status=format!("Signaling disconnected ({kind}).");if !w.stop.load(Ordering::Acquire){self.reconnect.failed(std::time::Instant::now());if !self.reconnect.wanted(){self.status.push_str(" Retry limit reached; connect manually.");}}ended=true;},
                    Ok(Event::Disconnected)=>{if job.is_none(){self.status="Disconnected".into();if !ended&&!w.stop.load(Ordering::Acquire){self.reconnect.failed(std::time::Instant::now());}}ended=true;},
                    Err(mpsc::TryRecvError::Empty)=>break,
                    Err(mpsc::TryRecvError::Disconnected)=>{if !ended&&!w.stop.load(Ordering::Acquire){self.reconnect.failed(std::time::Instant::now());self.status="Signaling worker exited.".into();}ended=true;break;}
                }
            }
        }
        if ended{self.worker.take();self.connected=false;self.busy=false;self.invitations.clear();}
        job
    }
}
