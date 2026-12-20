//! Worker-owned signaling connection. The UI never performs socket I/O.
use k256::ecdsa::SigningKey;
use sharecraft::{manager::Manager,remote_config::RemoteConfig,signaling::relay::Invitation};
use std::{io,path::PathBuf,sync::{Arc,atomic::{AtomicBool,Ordering},mpsc::{self,Receiver,SyncSender}},thread,time::{Duration,Instant}};
use crate::turn_secret::TurnSecret;
fn configured_ice(config:&RemoteConfig,secret:Option<&TurnSecret>)->io::Result<Vec<sharecraft::webrtc_engine::IceServer>>{
    if let Some(secret)=secret{return secret.ice(config);}
    match TurnSecret::from_environment(config)?{
        Some(secret)=>secret.ice(config),
        None if config.relay_only=>Err(io::Error::new(io::ErrorKind::InvalidInput,"relay-only mode requires TURN credentials")),
        None=>config.ice_servers(),
    }
}
enum Command{
    Decline(Invitation),
    Accept(Invitation),
    Text{peer:String,text:String},
    Files{peer:String,paths:Vec<PathBuf>},
}
enum Event{Connected,Presence(Vec<String>,Vec<String>,Instant),Invitations(Vec<Invitation>),Job(u64),Failed(io::ErrorKind),Disconnected}
#[derive(Default)]
pub struct Controller{
    worker:Option<Worker>,
    pub connected:bool,
    pub invitations:Vec<Invitation>,
    pub status:String,
    presence:Option<(Vec<String>,Vec<String>,Instant)>,
    busy:bool,
    pub reconnect:crate::remote_reconnect::Reconnect,
}
struct Worker{commands:SyncSender<Command>,events:Receiver<Event>,stop:Arc<AtomicBool>}
impl Drop for Worker{fn drop(&mut self){self.stop.store(true,Ordering::Release);}}
impl Controller{
    pub fn presence_label(&self,key:&str)->&'static str{
        if let Some((queried,online,at))=&self.presence{
            if self.connected&&at.elapsed()<Duration::from_secs(20)&&queried.iter().any(|k|k==key){
                return if online.iter().any(|k|k==key){"Online advertised"}else{"Not advertised"};
            }
        }
        "Presence unknown"
    }
    pub fn running(&self)->bool{self.worker.is_some()}
    pub fn busy(&self)->bool{self.busy}
    pub fn start(&mut self,config:RemoteConfig,key:Arc<SigningKey>,manager:Manager,root:PathBuf,turn:Option<Arc<TurnSecret>>,mut contacts:Vec<String>)->io::Result<()>{
        if self.running(){return Err(io::Error::other("disconnect first"));}
        config.validate()?;
        if !config.enabled{return Err(io::ErrorKind::PermissionDenied.into());}
        // Validate credentials before starting a worker or opening signaling.
        drop(configured_ice(&config,turn.as_deref())?);
        let manager=manager.with_relay_only(config.relay_only);
        let own=manager.public_id();contacts.retain(|k|k!=&own&&sharecraft::state::key_ok(k));contacts.sort();contacts.dedup();contacts.truncate(64);
        let (commands,rx)=mpsc::sync_channel(1);
        let (tx,events)=mpsc::sync_channel(8);
        let stop=Arc::new(AtomicBool::new(false));let flag=stop.clone();
        thread::Builder::new().name("desktop-signaling".into()).spawn(move||{
            let result=(||->io::Result<()>{
                // Fail before opening signaling if the explicit TURN input is incomplete.
                drop(configured_ice(&config,turn.as_deref())?);
                let mut client=config.connect(&key)?;
                if flag.load(Ordering::Acquire){return Ok(());}
                if config.advertise_presence{client.set_presence_viewers(&contacts)?;}
                let mut next_presence=Instant::now();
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
                                    if config.advertise_presence{client.set_presence_viewers(&[])?;}
                                    let id=manager.receive_remote(client,i,root,configured_ice(&config,turn.as_deref())?)?;
                                    let _=tx.send(Event::Job(id));return Ok(());
                                }
                                Command::Text{peer,text}=>{
                                    if config.advertise_presence{client.set_presence_viewers(&[])?;}
                                    let id=manager.send_remote_text(client,peer,text,configured_ice(&config,turn.as_deref())?)?;
                                    let _=tx.send(Event::Job(id));return Ok(());
                                }
                                Command::Files{peer,paths}=>{
                                    if config.advertise_presence{client.set_presence_viewers(&[])?;}
                                    let id=manager.send_remote_files(client,peer,paths,configured_ice(&config,turn.as_deref())?)?;
                                    let _=tx.send(Event::Job(id));return Ok(());
                                }
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected)=>return Ok(()),
                        Err(mpsc::RecvTimeoutError::Timeout)=>{
                            if config.query_presence&&Instant::now()>=next_presence{
                                let mut online=Vec::new();
                                for batch in contacts.chunks(32){online.extend(client.presence(batch)?);}
                                tx.try_send(Event::Presence(contacts.clone(),online,Instant::now())).map_err(|_|io::ErrorKind::BrokenPipe)?;
                                next_presence=Instant::now()+Duration::from_secs(5);
                            }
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
        self.connected=false;self.invitations.clear();self.presence=None;self.busy=self.worker.is_some();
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
                    Ok(Event::Presence(queried,online,at))=>{if !w.stop.load(Ordering::Acquire){self.presence=Some((queried,online,at));}},
                    Ok(Event::Invitations(list))=>{if !w.stop.load(Ordering::Acquire){self.invitations=list;self.busy=false;}},
                    Ok(Event::Job(id))=>{job=Some(id);self.status=format!("Signaling connection handed to transfer #{id}. Listening resumes after completion if enabled.");self.reconnect.handoff();ended=true;},
                    Ok(Event::Failed(kind))=>{self.status=format!("Signaling disconnected ({kind}).");if !w.stop.load(Ordering::Acquire){self.reconnect.failed(std::time::Instant::now());if !self.reconnect.wanted(){self.status.push_str(" Retry limit reached; connect manually.");}}ended=true;},
                    Ok(Event::Disconnected)=>{if job.is_none(){self.status="Disconnected".into();if !ended&&!w.stop.load(Ordering::Acquire){self.reconnect.failed(std::time::Instant::now());}}ended=true;},
                    Err(mpsc::TryRecvError::Empty)=>break,
                    Err(mpsc::TryRecvError::Disconnected)=>{if !ended&&!w.stop.load(Ordering::Acquire){self.reconnect.failed(std::time::Instant::now());self.status="Signaling worker exited.".into();}ended=true;break;}
                }
            }
        }
        if ended{self.worker.take();self.connected=false;self.busy=false;self.invitations.clear();self.presence=None;}
        job
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn presence_is_advisory_and_expires(){
        let mut c=Controller::default();c.connected=true;
        c.presence=Some((vec!["a".into(),"b".into()],vec!["a".into()],Instant::now()));
        assert_eq!(c.presence_label("a"),"Online advertised");assert_eq!(c.presence_label("b"),"Not advertised");assert_eq!(c.presence_label("c"),"Presence unknown");
        c.presence.as_mut().unwrap().2=Instant::now()-Duration::from_secs(21);
        assert_eq!(c.presence_label("a"),"Presence unknown");
        c.disconnect();assert!(c.presence.is_none());
    }
}
