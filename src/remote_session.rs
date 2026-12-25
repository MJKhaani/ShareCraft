//! Single-session orchestration on a dedicated blocking worker.
//! No automatic invitation acceptance. No file-transfer authorization.
use crate::{data_channel::Stream,public_id,signaling::{Kind,relay::{Invitation,InvitationStatus}},signaling_client::Client,webrtc_engine::{Peer,Channel},Session};
use k256::ecdsa::SigningKey;
use std::{io,sync::{Arc,atomic::{AtomicBool,Ordering}},thread,time::{Duration,Instant}};
use tokio::runtime::{Builder,Runtime};
use webrtc::ice_transport::ice_server::RTCIceServer;

const INVITE_TIME:Duration=Duration::from_secs(60);
const NEGOTIATE_TIME:Duration=Duration::from_secs(120);
const POLL:Duration=Duration::from_millis(200);
fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"unexpected remote signaling context")}
#[derive(Clone,Default)]
pub struct Cancellation(Arc<AtomicBool>,bool);
impl Cancellation{
    pub(crate) fn with_relay_only(mut self,enabled:bool)->Self{self.1=enabled;self}
    pub fn cancel(&self){self.0.store(true,Ordering::Release);}
    fn check(&self,until:Instant)->io::Result<()>{
        if self.0.load(Ordering::Acquire){return Err(io::Error::new(io::ErrorKind::Interrupted,"remote negotiation cancelled"));}
        if Instant::now()>=until{return Err(io::ErrorKind::TimedOut.into());}Ok(())
    }
}
/// Owns runtime and peer for the entire encrypted session lifetime.
/// Must be created, used and dropped outside asynchronous runtime threads.
pub struct RemoteSession{
    session:Option<Session<Stream<Channel>>>,
    peer:Peer,
    runtime:Runtime,
}
impl RemoteSession{
    pub fn session(&mut self)->&mut Session<Stream<Channel>>{self.session.as_mut().expect("live remote session")}
}
impl Drop for RemoteSession{
    fn drop(&mut self){
        self.session.take();
        let _=self.runtime.block_on(async{tokio::time::timeout(Duration::from_secs(5),self.peer.close()).await});
    }
}
fn runtime()->io::Result<Runtime>{Builder::new_multi_thread().worker_threads(2).enable_all().build()}
fn send(client:&mut Client,id:&str,key:&SigningKey,kind:Kind,payload:String,cancel:&Cancellation,until:Instant)->io::Result<()>{
    cancel.check(until)?;
    let mut result=client.send(id,key,kind,payload);
    loop{
        cancel.check(until)?;
        match result{
            Err(e) if e.kind()==io::ErrorKind::WouldBlock=>{thread::sleep(POLL);result=client.retry(id);}
            other=>return other,
        }
    }
}
fn receive(client:&mut Client,id:&str,kind:Kind,cancel:&Cancellation,until:Instant)->io::Result<String>{
    loop{
        cancel.check(until)?;
        if let Some(signal)=client.receive()?{
            if signal.session!=id||signal.kind!=kind{return Err(invalid());}
            cancel.check(until)?;return Ok(signal.payload);
        }
        thread::sleep(POLL);
    }
}
fn establish(client:&mut Client,key:&SigningKey,invitation:&Invitation,initiator:bool,servers:Vec<RTCIceServer>,cancel:&Cancellation)->io::Result<RemoteSession>{
    let until=Instant::now()+NEGOTIATE_TIME;
    let expected=if initiator{&invitation.responder}else{&invitation.initiator};
    let id=&invitation.session;
    cancel.check(until)?;
    let runtime=runtime()?;
    let peer=if cancel.1{
        runtime.block_on(Peer::with_policy(servers,webrtc::peer_connection::policy::ice_transport_policy::RTCIceTransportPolicy::Relay))?
    }else{runtime.block_on(Peer::new(servers))?};
    let result=(||{
        let channel=if initiator{
            let channel=runtime.block_on(peer.create_channel())?;
            let offer=runtime.block_on(peer.offer())?;
            send(client,id,key,Kind::Offer,offer,cancel,until)?;
            let answer=receive(client,id,Kind::Answer,cancel,until)?;
            runtime.block_on(peer.remote(&answer))?;channel
        }else{
            let mut incoming=peer.incoming_channel_on(&runtime.handle());
            let offer=receive(client,id,Kind::Offer,cancel,until)?;
            runtime.block_on(peer.remote(&offer))?;
            let answer=runtime.block_on(peer.answer())?;
            send(client,id,key,Kind::Answer,answer,cancel,until)?;
            runtime.block_on(async{
                tokio::time::timeout(Duration::from_secs(30),incoming.recv()).await.map_err(|_|io::Error::from(io::ErrorKind::TimedOut))?.ok_or_else(invalid)
            })?
        };
        cancel.check(until)?;
        runtime.block_on(channel.wait_open())?;
        cancel.check(until)?;
        let stream=Stream::new(channel,Duration::from_secs(3600),Duration::from_secs(120))?.with_cancel(cancel.0.clone());
        Session::handshake(stream,key,initiator,Some(expected))
    })();
    client.close_session(id);
    match result{
        Ok(session)=>Ok(RemoteSession{session:Some(session),peer,runtime}),
        Err(e)=>{let _=runtime.block_on(async{tokio::time::timeout(Duration::from_secs(5),peer.close()).await});Err(e)}
    }
}
/// Explicit outgoing action. Client must be dedicated to this negotiation.
pub fn initiate(client:&mut Client,key:&SigningKey,peer:&str,servers:Vec<RTCIceServer>,cancel:&Cancellation)->io::Result<RemoteSession>{
    let until=Instant::now()+INVITE_TIME;
    cancel.check(until)?;
    let invitation=client.invite(peer)?;
    let id=&invitation.session;
    let result=(||{
        if invitation.initiator!=public_id(key)||invitation.responder!=peer{return Err(invalid());}
        loop{
            cancel.check(until)?;
            match client.status(id)?{
                InvitationStatus::Pending=>thread::sleep(POLL),
                InvitationStatus::Accepted=>{client.start_accepted(id)?;break;}
                InvitationStatus::Declined=>return Err(crate::manager::denied()),
                InvitationStatus::Unavailable=>return Err(io::Error::new(io::ErrorKind::NotFound,"remote invitation unavailable")),
            }
        }
        establish(client,key,&invitation,true,servers,cancel)
    })();
    if result.is_err(){client.close_session(id);client.disconnect();}
    result
}
/// Caller has explicitly approved this exact invitation from Client::invitations.
/// This grants negotiation only; transfer approval remains a separate step.
pub fn accept(client:&mut Client,key:&SigningKey,invitation:&Invitation,servers:Vec<RTCIceServer>,cancel:&Cancellation)->io::Result<RemoteSession>{
    if invitation.responder!=public_id(key){return Err(invalid());}
    cancel.check(Instant::now()+INVITE_TIME)?;
    client.decide(invitation,true)?;
    let result=establish(client,key,invitation,false,servers,cancel);
    if result.is_err(){client.close_session(&invitation.session);client.disconnect();}
    result
}
