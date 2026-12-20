//! Synchronous experimental client; call from a worker, never the GUI thread.
//! Plaintext loopback or explicit TLS feature. No automatic connections or transfer authorization.
use crate::{public_id,state::key_ok,signaling::{self,Kind,Negotiation,Signal,relay::{Invitation,InvitationStatus}},signaling_wire::{Request,Reply,read_frame,write_frame,REQUEST_TIME,Wire}};
use k256::ecdsa::SigningKey;
use std::{collections::{BTreeMap,BTreeSet},io,net::{SocketAddr,TcpStream},time::Instant};
const MAX_SESSIONS:usize=16;
const MAX_IDS:usize=4096;
fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"invalid signaling reply or state")}
struct Active{negotiation:Negotiation,pending:Option<Vec<u8>>}
pub struct Client{
    stream:Option<Box<dyn Wire+Send>>,local:String,
    outgoing:BTreeMap<String,Invitation>,
    incoming:BTreeMap<String,Invitation>,
    active:BTreeMap<String,Active>,
    used:BTreeSet<String>,
}
impl Client{
    pub fn connect_local(address:SocketAddr,identity:&SigningKey)->io::Result<Self>{
        if !address.ip().is_loopback()||address.port()==0{return Err(invalid());}
        let stream=TcpStream::connect_timeout(&address,REQUEST_TIME)?;
        stream.set_nodelay(true)?;
        Self::authenticate(Box::new(stream),identity)
    }
    #[cfg(feature="signaling-tls")]
    pub fn connect_tls(address:SocketAddr,name:rustls::pki_types::ServerName<'static>,config:std::sync::Arc<rustls::ClientConfig>,identity:&SigningKey)->io::Result<Self>{
        let socket=TcpStream::connect_timeout(&address,REQUEST_TIME)?;
        Self::authenticate(crate::signaling_tls::connect(socket,name,config)?,identity)
    }
    fn authenticate(mut stream:Box<dyn Wire+Send>,identity:&SigningKey)->io::Result<Self>{
        let local=public_id(identity);
        write_frame(&mut stream,&Request::Hello{peer:local.clone()})?;
        let Reply::Challenge{nonce}=read_frame(&mut stream,Instant::now()+REQUEST_TIME)? else{return Err(invalid());};
        write_frame(&mut stream,&Request::Authenticate{proof:signaling::relay::prove(identity,&nonce)?})?;
        if !matches!(read_frame::<Reply>(&mut stream,Instant::now()+REQUEST_TIME)?,Reply::Ok){return Err(invalid());}
        Ok(Self{stream:Some(stream),local,outgoing:Default::default(),incoming:Default::default(),active:Default::default(),used:Default::default()})
    }
    fn call(&mut self,request:Request)->io::Result<Reply>{
        let result=(||{
            let stream=self.stream.as_mut().ok_or_else(||io::Error::new(io::ErrorKind::NotConnected,"signaling disconnected"))?;
            write_frame(stream,&request)?;
            read_frame::<Reply>(stream,Instant::now()+REQUEST_TIME)
        })();
        // An I/O failure may leave framing or server state ambiguous. Never reuse socket.
        if result.is_err(){self.disconnect();}
        match result?{
            Reply::Error{code} if code=="queue_full"=>Err(io::Error::new(io::ErrorKind::WouldBlock,"signaling recipient queue full")),
            Reply::Error{..}=>Err(io::Error::other("signaling request rejected")),
            r=>Ok(r),
        }
    }
    pub fn disconnect(&mut self){
        self.stream.take();
        self.outgoing.clear();self.incoming.clear();self.active.clear();
    }
    fn unexpected<T>(&mut self)->io::Result<T>{self.disconnect();Err(invalid())}
    fn sweep(&mut self){self.active.retain(|_,a|!a.negotiation.expired());}
    fn check_capacity(&mut self,id:&str)->io::Result<()>{
        self.sweep();
        if self.active.len()>=MAX_SESSIONS||self.used.len()>=MAX_IDS||self.used.contains(id){return Err(invalid());}
        Ok(())
    }
    pub fn invite(&mut self,peer:&str)->io::Result<Invitation>{
        if !key_ok(peer)||peer==self.local||self.outgoing.len()>=MAX_SESSIONS{return Err(invalid());}
        let Reply::Invitation{invitation}=self.call(Request::Invite{receiver:peer.into()})? else{return self.unexpected();};
        if invitation.initiator!=self.local||invitation.responder!=peer||self.outgoing.contains_key(&invitation.session)||self.used.contains(&invitation.session){
            return self.unexpected();
        }
        Negotiation::new(self.local.clone(),peer.into(),invitation.session.clone(),true)?;
        self.outgoing.insert(invitation.session.clone(),invitation.clone());Ok(invitation)
    }
    pub fn invitations(&mut self)->io::Result<Vec<Invitation>>{
        let Reply::Invitations{invitations}=self.call(Request::Invitations)? else{return self.unexpected();};
        if invitations.len()>MAX_SESSIONS{return self.unexpected();}
        let mut next=BTreeMap::new();
        for i in &invitations{
            if i.responder!=self.local||self.used.contains(&i.session)||Negotiation::new(self.local.clone(),i.initiator.clone(),i.session.clone(),false).is_err()||next.insert(i.session.clone(),i.clone()).is_some(){return self.unexpected();}
        }
        self.incoming=next;Ok(invitations)
    }
    pub fn status(&mut self,id:&str)->io::Result<InvitationStatus>{
        if !self.outgoing.contains_key(id){return Err(invalid());}
        let Reply::InvitationStatus{status}=self.call(Request::InvitationStatus{session:id.into()})? else{return self.unexpected();};
        if matches!(status,InvitationStatus::Declined|InvitationStatus::Unavailable){self.outgoing.remove(id);}
        Ok(status)
    }
    /// The caller must obtain explicit receiver consent before calling with true.
    pub fn decide(&mut self,invitation:&Invitation,accept:bool)->io::Result<()>{
        let id=&invitation.session;
        if self.incoming.get(id)!=Some(invitation){return Err(invalid());}
        let negotiation=if accept{
            self.check_capacity(id)?;
            Some(Negotiation::new(self.local.clone(),invitation.initiator.clone(),id.clone(),false)?)
        }else{None};
        if !matches!(self.call(Request::Decide{session:id.clone(),accept})?,Reply::Ok){return self.unexpected();}
        self.incoming.remove(id);
        if let Some(negotiation)=negotiation{
            self.used.insert(id.clone());self.active.insert(id.clone(),Active{negotiation,pending:None});
        }
        Ok(())
    }
    pub fn start_accepted(&mut self,id:&str)->io::Result<()>{
        self.check_capacity(id)?;
        let invitation=self.outgoing.get(id).cloned().ok_or_else(invalid)?;
        if self.status(id)?!=InvitationStatus::Accepted{return Err(invalid());}
        let negotiation=Negotiation::new(self.local.clone(),invitation.responder,id.into(),true)?;
        self.outgoing.remove(id);self.used.insert(id.into());
        self.active.insert(id.into(),Active{negotiation,pending:None});Ok(())
    }
    /// Queue-full retains exactly the signed message for retry.
    pub fn send(&mut self,id:&str,identity:&SigningKey,kind:Kind,payload:String)->io::Result<()>{
        self.sweep();
        let a=self.active.get_mut(id).ok_or_else(invalid)?;
        if a.pending.is_some(){return Err(io::Error::new(io::ErrorKind::WouldBlock,"retry pending signal first"));}
        a.pending=Some(a.negotiation.send(identity,kind,payload)?);
        self.retry(id)
    }
    pub fn retry(&mut self,id:&str)->io::Result<()>{
        self.sweep();
        let bytes=self.active.get(id).and_then(|a|a.pending.clone()).ok_or_else(invalid)?;
        let signal=serde_json::from_slice(&bytes).map_err(|_|invalid())?;
        match self.call(Request::Route{signal}){
            Ok(Reply::Ok)=>{if let Some(a)=self.active.get_mut(id){a.pending=None;}Ok(())},
            Err(e) if e.kind()==io::ErrorKind::WouldBlock=>Err(e),
            Err(e)=>{self.active.remove(id);Err(e)},
            _=>self.unexpected(),
        }
    }
    /// Never expose an unverified payload to the caller.
    pub fn receive(&mut self)->io::Result<Option<Signal>>{
        self.sweep();
        match self.call(Request::Receive)?{
            Reply::Empty=>Ok(None),
            Reply::Message{signal}=>{
                let bytes=serde_json::to_vec(&signal).map_err(|_|invalid())?;
                let raw:Signal=serde_json::from_slice(&bytes).map_err(|_|invalid())?;
                let active=self.active.get_mut(&raw.session).ok_or_else(invalid)?;
                active.negotiation.receive(&bytes).map(Some)
            }
            _=>self.unexpected(),
        }
    }
    pub fn set_presence(&mut self,enabled:bool)->io::Result<()>{
        if matches!(self.call(Request::SetPresence{enabled})?,Reply::Ok){Ok(())}else{self.unexpected()}
    }
    pub fn set_presence_viewers(&mut self,viewers:&[String])->io::Result<()>{
        let unique:BTreeSet<_>=viewers.iter().collect();
        if viewers.len()>64||unique.len()!=viewers.len()||viewers.iter().any(|p|!key_ok(p)||p==&self.local){return Err(invalid());}
        if matches!(self.call(Request::SetPresenceViewers{viewers:viewers.to_vec()})?,Reply::Ok){Ok(())}else{self.unexpected()}
    }
    pub fn presence(&mut self,peers:&[String])->io::Result<Vec<String>>{
        let requested:BTreeSet<_>=peers.iter().collect();
        if peers.len()>32||requested.len()!=peers.len()||peers.iter().any(|p|!key_ok(p)||p==&self.local){return Err(invalid());}
        let Reply::Presence{online}=self.call(Request::Presence{peers:peers.to_vec()})? else{return self.unexpected();};
        let returned:BTreeSet<_>=online.iter().collect();
        if online.len()!=returned.len()||!returned.is_subset(&requested){return self.unexpected();}
        Ok(online)
    }
    pub fn ping(&mut self)->io::Result<()>{
        if matches!(self.call(Request::Ping)?,Reply::Ok){Ok(())}else{self.unexpected()}
    }
    pub fn close_session(&mut self,id:&str){self.active.remove(id);self.outgoing.remove(id);self.incoming.remove(id);}
}
impl Drop for Client{fn drop(&mut self){self.disconnect();}}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn refuses_nonloopback(){
        assert!(Client::connect_local("192.0.2.1:52639".parse().unwrap(),&crate::identity()).is_err());
    }
}
