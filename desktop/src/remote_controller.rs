//! Worker-owned signaling connection. The UI never performs socket I/O.
use k256::ecdsa::SigningKey;
use sharecraft::{manager::Manager,remote_config::RemoteConfig,signaling::relay::Invitation};
use std::{io,path::PathBuf,sync::{Arc,Mutex,atomic::{AtomicBool,Ordering},mpsc::{self,Receiver,SyncSender}},thread,time::{Duration,Instant}};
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
enum Event{Connected,Presence(Vec<String>,Vec<String>,Instant),Invitations(Vec<Invitation>),Declined(Vec<Invitation>),Job(u64),Failed(io::ErrorKind),Disconnected}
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
struct Worker{commands:SyncSender<Command>,events:Receiver<Event>,stop:Arc<AtomicBool>,contacts:Arc<Mutex<Contacts>>,own:String,presence_enabled:bool}
impl Drop for Worker{fn drop(&mut self){self.stop.store(true,Ordering::Release);}}
fn normalized_contacts(mut contacts:Vec<String>,own:&str)->Vec<String>{
    contacts.retain(|k|k!=own&&sharecraft::state::key_ok(k));contacts.sort();contacts.dedup();contacts.truncate(64);contacts
}
#[derive(Clone,Debug,Default,PartialEq,Eq)]
struct Contacts{queries:Vec<String>,viewers:Vec<String>}
impl Contacts{
    fn new(queries:Vec<String>,viewers:Vec<String>,own:&str)->Self{
        let queries=normalized_contacts(queries,own);
        // Viewer set is independently capped and may include remembered peers
        // outside the first 64 query targets.
        Self{queries,viewers:normalized_contacts(viewers,own)}
    }
}
fn contact_snapshot(contacts:&Mutex<Contacts>)->io::Result<Contacts>{
    contacts.lock().map(|list|list.clone()).map_err(|_|io::Error::other("presence contact state unavailable"))
}
impl Controller{
    /// Replace the desired snapshot, not the transfer command queue. Multiple
    /// edits coalesce; a full command queue cannot lose a revocation.
    pub fn update_contacts(&mut self,contacts:Vec<String>,viewers:Vec<String>){
        let Some(w)=self.worker.as_ref()else{return;};
        if !w.presence_enabled||w.stop.load(Ordering::Acquire){return;}
        let next=Contacts::new(contacts,viewers,&w.own);
        match w.contacts.lock(){
            Ok(mut current)=>{if *current!=next{*current=next;self.presence=None;}}
            Err(_)=>{w.stop.store(true,Ordering::Release);self.connected=false;self.presence=None;self.status="Presence state unavailable; disconnecting.".into();}
        }
    }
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
    pub fn start(&mut self,config:RemoteConfig,key:Arc<SigningKey>,manager:Manager,root:PathBuf,turn:Option<Arc<TurnSecret>>,contacts:Vec<String>,viewers:Vec<String>)->io::Result<()>{
        if self.running(){return Err(io::Error::other("disconnect first"));}
        config.validate()?;
        if !config.enabled{return Err(io::ErrorKind::PermissionDenied.into());}
        // Validate credentials before starting a worker or opening signaling.
        drop(configured_ice(&config,turn.as_deref())?);
        let manager=manager.with_relay_only(config.relay_only);
        let own=manager.public_id();let contacts=Arc::new(Mutex::new(Contacts::new(contacts,viewers,&own)));
        let desired=contacts.clone();let presence_enabled=config.advertise_presence||config.query_presence;
        let (commands,rx)=mpsc::sync_channel(1);
        let (tx,events)=mpsc::sync_channel(8);
        let stop=Arc::new(AtomicBool::new(false));let flag=stop.clone();
        thread::Builder::new().name("desktop-signaling".into()).spawn(move||{
            let result=(||->io::Result<()>{
                // Fail before opening signaling if the explicit TURN input is incomplete.
                drop(configured_ice(&config,turn.as_deref())?);
                let mut client=config.connect(&key)?;
                if flag.load(Ordering::Acquire){return Ok(());}
                let mut contacts=contact_snapshot(&desired)?;
                if config.advertise_presence{client.set_presence_viewers(&contacts.viewers)?;}
                let mut next_presence=Instant::now();
                tx.try_send(Event::Connected).map_err(|_|io::ErrorKind::BrokenPipe)?;
                let mut previous=Vec::new();
                loop{
                    if flag.load(Ordering::Acquire){return Ok(());}
                    if presence_enabled{
                        let next=contact_snapshot(&desired)?;
                        if next!=contacts{
                            // A rejected revocation terminates the connection,
                            // rather than continuing with obsolete server grants.
                            if config.advertise_presence&&next.viewers!=contacts.viewers{client.set_presence_viewers(&next.viewers)?;}
                            contacts=next;next_presence=Instant::now();
                        }
                    }
                    match rx.recv_timeout(Duration::from_millis(500)){
                        Ok(command)=>{
                            if flag.load(Ordering::Acquire){return Ok(());}
                            match command{
                                Command::Decline(i)=>{client.decide(&i,false)?;let invitations=client.invitations()?;tx.try_send(Event::Declined(invitations.clone())).map_err(|_|io::ErrorKind::BrokenPipe)?;previous=invitations;},
                                Command::Accept(i)=>{
                                    if config.advertise_presence{client.set_presence_viewers(&[])?;}
                                    if flag.load(Ordering::Acquire){return Ok(());}
                                    let id=manager.receive_remote(client,i,root,configured_ice(&config,turn.as_deref())?)?;
                                    if flag.load(Ordering::Acquire)||tx.send(Event::Job(id)).is_err(){let _=manager.cancel(id);}
                                    return Ok(());
                                }
                                Command::Text{peer,text}=>{
                                    if config.advertise_presence{client.set_presence_viewers(&[])?;}
                                    if flag.load(Ordering::Acquire){return Ok(());}
                                    let id=manager.send_remote_text(client,peer,text,configured_ice(&config,turn.as_deref())?)?;
                                    if flag.load(Ordering::Acquire)||tx.send(Event::Job(id)).is_err(){let _=manager.cancel(id);}
                                    return Ok(());
                                }
                                Command::Files{peer,paths}=>{
                                    if config.advertise_presence{client.set_presence_viewers(&[])?;}
                                    if flag.load(Ordering::Acquire){return Ok(());}
                                    let id=manager.send_remote_files(client,peer,paths,configured_ice(&config,turn.as_deref())?)?;
                                    if flag.load(Ordering::Acquire)||tx.send(Event::Job(id)).is_err(){let _=manager.cancel(id);}
                                    return Ok(());
                                }
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected)=>return Ok(()),
                        Err(mpsc::RecvTimeoutError::Timeout)=>{
                            if config.query_presence&&Instant::now()>=next_presence&&contact_snapshot(&desired)?==contacts{
                                let mut online=Vec::new();
                                for batch in contacts.queries.chunks(32){online.extend(client.presence(batch)?);}
                                tx.try_send(Event::Presence(contacts.queries.clone(),online,Instant::now())).map_err(|_|io::ErrorKind::BrokenPipe)?;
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
        self.worker=Some(Worker{commands,events,stop,contacts,own,presence_enabled});self.connected=false;self.busy=false;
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
                    Ok(Event::Presence(queried,online,at))=>{if !w.stop.load(Ordering::Acquire)&&contact_snapshot(&w.contacts).is_ok_and(|current|current.queries==queried){self.presence=Some((queried,online,at));}},
                    Ok(Event::Invitations(list))=>{if !w.stop.load(Ordering::Acquire){self.invitations=list;}},
                    Ok(Event::Declined(list))=>{if !w.stop.load(Ordering::Acquire){self.invitations=list;self.busy=false;}},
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
    #[test]fn passive_refresh_cannot_acknowledge_an_inflight_command(){
        let (commands,_)=mpsc::sync_channel(1);
        let (tx,events)=mpsc::sync_channel(2);
        let mut c=Controller::default();c.connected=true;c.busy=true;
        c.worker=Some(Worker{commands,events,stop:Arc::new(AtomicBool::new(false)),contacts:Default::default(),own:String::new(),presence_enabled:false});
        tx.send(Event::Invitations(vec![])).unwrap();c.poll();assert!(c.busy());
        tx.send(Event::Declined(vec![])).unwrap();c.poll();assert!(!c.busy());
    }
    #[test]fn desired_contacts_coalesce_and_invalidate_cached_presence(){
        let own=sharecraft::public_id(&sharecraft::identity());
        let a=sharecraft::public_id(&sharecraft::identity());
        let b=sharecraft::public_id(&sharecraft::identity());
        let (commands,_)=mpsc::sync_channel(1);
        let (_,events)=mpsc::sync_channel(1);
        let desired=Arc::new(Mutex::new(Contacts{queries:vec![a.clone()],viewers:vec![a.clone()]}));
        let mut c=Controller::default();c.connected=true;
        c.worker=Some(Worker{commands,events,stop:Arc::new(AtomicBool::new(false)),contacts:desired.clone(),own:own.clone(),presence_enabled:true});
        c.presence=Some((vec![a.clone()],vec![a],Instant::now()));
        c.update_contacts(vec![own,b.clone(),b.clone(),"invalid".into()],vec![]);
        assert_eq!(contact_snapshot(&desired).unwrap(),Contacts{queries:vec![b],viewers:vec![]});assert!(c.presence.is_none());
        c.update_contacts(vec![],vec![]);assert_eq!(contact_snapshot(&desired).unwrap(),Contacts::default());
    }
    #[test]fn presence_is_advisory_and_expires(){
        let mut c=Controller::default();c.connected=true;
        c.presence=Some((vec!["a".into(),"b".into()],vec!["a".into()],Instant::now()));
        assert_eq!(c.presence_label("a"),"Online advertised");assert_eq!(c.presence_label("b"),"Not advertised");assert_eq!(c.presence_label("c"),"Presence unknown");
        c.presence.as_mut().unwrap().2=Instant::now()-Duration::from_secs(21);
        assert_eq!(c.presence_label("a"),"Presence unknown");
        c.disconnect();assert!(c.presence.is_none());
    }
}
