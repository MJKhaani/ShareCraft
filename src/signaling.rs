//! Experimental independent signaling envelope. No network service or ICE engine.
use crate::{decode,hash256,invalid,public_id};
use k256::ecdsa::{signature::hazmat::{PrehashSigner,PrehashVerifier},Signature,SigningKey,VerifyingKey};
use serde::{Deserialize,Serialize};
use std::io;
use rand_core::{OsRng,RngCore};
use base64::{engine::general_purpose::STANDARD,Engine};

pub const MAX_SIGNAL:usize=128*1024;
const MAX_PAYLOAD:usize=64*1024;
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum Kind{Offer,Answer,Ice}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signal{
    pub version:u8,
    pub session:String,
    pub from:String,
    pub to:String,
    pub sequence:u32,
    pub kind:Kind,
    pub payload:String,
    pub signature:String,
}
pub fn new_session()->String{
    let mut bytes=[0u8;32];OsRng.fill_bytes(&mut bytes);STANDARD.encode(bytes)
}
fn canonical<const N:usize>(s:&str)->io::Result<[u8;N]>{
    let bytes=decode::<N>(s)?;
    if STANDARD.encode(bytes)!=s{return Err(invalid("noncanonical signaling field"));}
    Ok(bytes)
}
fn key(s:&str)->io::Result<VerifyingKey>{
    VerifyingKey::from_sec1_bytes(&canonical::<33>(s)?).map_err(|_|invalid("invalid signaling identity"))
}
impl Signal{
    fn digest(&self)->io::Result<[u8;32]>{
        if self.version!=1||self.from==self.to||self.payload.is_empty()||self.payload.len()>MAX_PAYLOAD{
            return Err(invalid("invalid signaling envelope"));
        }
        let session=canonical::<32>(&self.session)?;
        key(&self.from)?;key(&self.to)?;
        let mut data=b"ShareCraft signaling v1\0".to_vec();
        data.extend_from_slice(&session);
        data.extend_from_slice(&canonical::<33>(&self.from)?);
        data.extend_from_slice(&canonical::<33>(&self.to)?);
        data.extend_from_slice(&self.sequence.to_be_bytes());
        data.push(match self.kind{Kind::Offer=>1,Kind::Answer=>2,Kind::Ice=>3});
        data.extend_from_slice(&(self.payload.len() as u32).to_be_bytes());
        data.extend_from_slice(self.payload.as_bytes());
        Ok(hash256(&data))
    }
    pub fn sign(identity:&SigningKey,to:String,session:String,sequence:u32,kind:Kind,payload:String)->io::Result<Self>{
        let mut signal=Self{version:1,session,from:public_id(identity),to,sequence,kind,payload,signature:String::new()};
        let signature:Signature=identity.sign_prehash(&signal.digest()?).map_err(|_|invalid("signaling signature failed"))?;
        signal.signature=STANDARD.encode(signature.to_bytes());
        signal.encode()?;
        Ok(signal)
    }
    pub fn encode(&self)->io::Result<Vec<u8>>{
        let bytes=serde_json::to_vec(self).map_err(|_|invalid("signaling serialization failed"))?;
        if bytes.len()>MAX_SIGNAL{return Err(invalid("signaling envelope too large"));}
        Ok(bytes)
    }
    /// Verify only against a caller-pinned session, peer and next sequence.
    /// Caller must advance sequence atomically after acceptance and expire sessions.
    pub fn parse_verified(bytes:&[u8],recipient:&str,peer:&str,session:&str,next:u32)->io::Result<Self>{
        if bytes.len()>MAX_SIGNAL{return Err(invalid("signaling envelope too large"));}
        let signal:Self=serde_json::from_slice(bytes).map_err(|_|invalid("invalid signaling JSON"))?;
        if signal.to!=recipient||signal.from!=peer||signal.session!=session||signal.sequence!=next{
            return Err(invalid("unexpected signaling context"));
        }
        let sig=Signature::from_slice(&canonical::<64>(&signal.signature)?).map_err(|_|invalid("invalid signaling signature"))?;
        key(peer)?.verify_prehash(&signal.digest()?,&sig).map_err(|_|invalid("signaling signature mismatch"))?;
        Ok(signal)
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn signed_context_and_tamper(){
        let a=crate::identity();let b=crate::identity();let from=public_id(&a);let to=public_id(&b);let session=new_session();
        let mut s=Signal::sign(&a,to.clone(),session.clone(),0,Kind::Offer,"test SDP".into()).unwrap();
        let bytes=s.encode().unwrap();
        assert!(Signal::parse_verified(&bytes,&to,&from,&session,0).is_ok());
        assert!(Signal::parse_verified(&bytes,&to,&from,&session,1).is_err());
        assert!(Signal::parse_verified(&bytes,&to,&from,&new_session(),0).is_err());
        s.payload.push('x');
        assert!(Signal::parse_verified(&s.encode().unwrap(),&to,&from,&session,0).is_err());
        assert!(Signal::parse_verified(&vec![0;MAX_SIGNAL+1],&to,&from,&session,0).is_err());
    }
    #[test]fn invalid_targets_and_payloads(){
        let a=crate::identity();let b=crate::identity();
        assert!(Signal::sign(&a,public_id(&a),new_session(),0,Kind::Offer,"x".into()).is_err());
        assert!(Signal::sign(&a,public_id(&b),new_session(),0,Kind::Ice,"x".repeat(MAX_PAYLOAD+1)).is_err());
    }
}


/// One explicitly authorized negotiation. No implicit acceptance of offers.
/// Keep this state under exclusive ownership (or a mutex) for each session.
pub struct Negotiation {
    local:String,
    peer:String,
    session:String,
    initiator:bool,
    deadline:std::time::Instant,
    sent:u32,
    received:u32,
    offered:bool,
    answered:bool,
    closed:bool,
}
const SESSION_LIFETIME:std::time::Duration=std::time::Duration::from_secs(120);
const MAX_SIGNALS:u32=256;
impl Negotiation {
    pub fn new(local:String,peer:String,session:String,initiator:bool)->io::Result<Self>{
        key(&local)?;key(&peer)?;canonical::<32>(&session)?;
        if local==peer{return Err(invalid("self negotiation"));}
        Ok(Self{local,peer,session,initiator,deadline:std::time::Instant::now()+SESSION_LIFETIME,sent:0,received:0,offered:false,answered:false,closed:false})
    }
    pub fn expired(&self)->bool{self.closed||std::time::Instant::now()>=self.deadline}
    pub fn close(&mut self){self.closed=true;}
    pub fn answered(&self)->bool{self.answered&&!self.expired()}
    fn check(&self,kind:Kind,outgoing:bool)->io::Result<()>{
        if self.expired(){return Err(invalid("negotiation closed or expired"));}
        if (if outgoing{self.sent}else{self.received})>=MAX_SIGNALS{return Err(invalid("signaling message limit"));}
        let from_initiator=outgoing==self.initiator;
        let allowed=match kind{
            Kind::Offer=>from_initiator&&!self.offered,
            Kind::Answer=>!from_initiator&&self.offered&&!self.answered,
            Kind::Ice=>self.offered&&(from_initiator||self.answered),
        };
        if !allowed{return Err(invalid("unexpected signaling transition"));}
        Ok(())
    }
    fn advance(&mut self,kind:Kind,outgoing:bool){
        match kind{Kind::Offer=>self.offered=true,Kind::Answer=>self.answered=true,Kind::Ice=>{}}
        if outgoing{self.sent+=1;}else{self.received+=1;}
    }
    /// Generate the next signed message. If delivery fails, retry the same bytes
    /// or close the session; do not generate a replacement sequence.
    pub fn send(&mut self,identity:&SigningKey,kind:Kind,payload:String)->io::Result<Vec<u8>>{
        if public_id(identity)!=self.local{return Err(invalid("wrong local identity"));}
        self.check(kind,true)?;
        let bytes=Signal::sign(identity,self.peer.clone(),self.session.clone(),self.sent,kind,payload)?.encode()?;
        self.advance(kind,true);Ok(bytes)
    }
    /// Verify and consume the next incoming sequence as one mutable operation.
    pub fn receive(&mut self,bytes:&[u8])->io::Result<Signal>{
        if self.expired(){return Err(invalid("negotiation closed or expired"));}
        let signal=Signal::parse_verified(bytes,&self.local,&self.peer,&self.session,self.received)?;
        self.check(signal.kind,false)?;
        self.advance(signal.kind,false);Ok(signal)
    }
}
#[cfg(test)]
mod negotiation_tests{
    use super::*;
    #[test]fn ordered_exchange_and_replay(){
        let a=crate::identity();let b=crate::identity();let ak=public_id(&a);let bk=public_id(&b);let id=new_session();
        let mut x=Negotiation::new(ak.clone(),bk.clone(),id.clone(),true).unwrap();
        let mut y=Negotiation::new(bk,ak,id,false).unwrap();
        assert!(x.send(&a,Kind::Ice,"candidate".into()).is_err());
        assert!(y.send(&b,Kind::Answer,"answer".into()).is_err());
        let offer=x.send(&a,Kind::Offer,"offer".into()).unwrap();
        y.receive(&offer).unwrap();assert!(y.receive(&offer).is_err());
        assert!(x.send(&a,Kind::Offer,"duplicate".into()).is_err());
        let answer=y.send(&b,Kind::Answer,"answer".into()).unwrap();
        x.receive(&answer).unwrap();assert!(x.answered()&&y.answered());
        let first=x.send(&a,Kind::Ice,"first".into()).unwrap();
        let second=x.send(&a,Kind::Ice,"second".into()).unwrap();
        assert!(y.receive(&second).is_err());y.receive(&first).unwrap();y.receive(&second).unwrap();
        y.close();assert!(y.receive(&second).is_err());
    }
    #[test]fn expiry_and_limit(){
        let a=crate::identity();let b=crate::identity();
        let mut x=Negotiation::new(public_id(&a),public_id(&b),new_session(),true).unwrap();
        x.deadline=std::time::Instant::now();
        assert!(x.send(&a,Kind::Offer,"offer".into()).is_err());
        let mut x=Negotiation::new(public_id(&a),public_id(&b),new_session(),true).unwrap();
        x.sent=MAX_SIGNALS;
        assert!(x.send(&a,Kind::Offer,"offer".into()).is_err());
    }
}


/// Process-local admission registry. Retired IDs are never evicted during
/// its lifetime. Exhaustion fails closed rather than silently allowing replay.
/// A fresh registry requires a fresh authenticated admission epoch.
pub struct Registry{
    local:String,
    active:std::collections::BTreeMap<String,Negotiation>,
    used:std::collections::BTreeSet<String>,
}
pub const MAX_NEGOTIATIONS:usize=16;
pub const MAX_SESSION_IDS:usize=4096;
impl Registry{
    pub fn new(local:String)->io::Result<Self>{
        key(&local)?;
        Ok(Self{local,active:Default::default(),used:Default::default()})
    }
    pub fn sweep(&mut self){self.active.retain(|_,n|!n.expired());}
    pub fn active_count(&mut self)->usize{self.sweep();self.active.len()}
    fn capacity(&mut self,id:&str)->io::Result<()>{
        self.sweep();
        canonical::<32>(id)?;
        if self.used.contains(id){return Err(invalid("session ID already used"));}
        if self.active.len()>=MAX_NEGOTIATIONS||self.used.len()>=MAX_SESSION_IDS{
            return Err(invalid("signaling registry capacity reached"));
        }
        Ok(())
    }
    /// Locally initiated, explicitly selected peer.
    pub fn initiate(&mut self,peer:String)->io::Result<String>{
        let id=new_session();self.capacity(&id)?;
        let n=Negotiation::new(self.local.clone(),peer,id.clone(),true)?;
        self.used.insert(id.clone());self.active.insert(id.clone(),n);Ok(id)
    }
    /// Admit only after external authorization of the exact peer and ID.
    /// The first offer must verify before either capacity or replay state is consumed.
    pub fn admit_offer(&mut self,peer:&str,id:&str,bytes:&[u8])->io::Result<Signal>{
        self.capacity(id)?;
        let mut n=Negotiation::new(self.local.clone(),peer.into(),id.into(),false)?;
        let signal=n.receive(bytes)?;
        if signal.kind!=Kind::Offer{return Err(invalid("initial offer required"));}
        self.used.insert(id.into());self.active.insert(id.into(),n);Ok(signal)
    }
    pub fn send(&mut self,id:&str,identity:&SigningKey,kind:Kind,payload:String)->io::Result<Vec<u8>>{
        self.sweep();
        self.active.get_mut(id).ok_or_else(||invalid("unknown or retired negotiation"))?.send(identity,kind,payload)
    }
    pub fn receive(&mut self,id:&str,bytes:&[u8])->io::Result<Signal>{
        self.sweep();
        self.active.get_mut(id).ok_or_else(||invalid("unknown or retired negotiation"))?.receive(bytes)
    }
    pub fn close(&mut self,id:&str)->bool{self.active.remove(id).is_some()}
}
#[cfg(test)]
mod registry_tests{
    use super::*;
    #[test]fn verified_admission_and_retirement(){
        let a=crate::identity();let b=crate::identity();
        let mut x=Registry::new(public_id(&a)).unwrap();let mut y=Registry::new(public_id(&b)).unwrap();
        let id=x.initiate(public_id(&b)).unwrap();
        let offer=x.send(&id,&a,Kind::Offer,"offer".into()).unwrap();
        assert!(y.admit_offer(&public_id(&a),&id,b"invalid").is_err());
        assert_eq!(y.active_count(),0);
        y.admit_offer(&public_id(&a),&id,&offer).unwrap();
        assert!(y.admit_offer(&public_id(&a),&id,&offer).is_err());
        let answer=y.send(&id,&b,Kind::Answer,"answer".into()).unwrap();
        x.receive(&id,&answer).unwrap();
        assert!(y.close(&id));
        assert!(y.admit_offer(&public_id(&a),&id,&offer).is_err());
        assert!(y.receive(&id,&offer).is_err());
    }
    #[test]fn expiration_releases_only_active_slot(){
        let a=crate::identity();let b=crate::identity();
        let mut r=Registry::new(public_id(&a)).unwrap();
        let id=r.initiate(public_id(&b)).unwrap();
        r.active.get_mut(&id).unwrap().deadline=std::time::Instant::now();
        assert_eq!(r.active_count(),0);
        assert!(r.capacity(&id).is_err());
    }
    #[test]fn bounded_registry_fails_closed(){
        let a=crate::identity();let b=crate::identity();
        let mut r=Registry::new(public_id(&a)).unwrap();
        for _ in 0..MAX_NEGOTIATIONS{r.initiate(public_id(&b)).unwrap();}
        assert!(r.initiate(public_id(&b)).is_err());
        r.active.clear();
        while r.used.len()<MAX_SESSION_IDS{r.used.insert(new_session());}
        assert!(r.initiate(public_id(&b)).is_err());
    }
}


/// Transport-independent routing state for an opt-in signaling service.
/// The network adapter must bind each challenge and authenticated handle
/// to exactly one TLS connection and enforce connection/IP rate limits.
pub mod relay {
    use super::*;
    use std::{collections::{BTreeMap,BTreeSet,VecDeque},time::{Duration,Instant}};
    const MAX_CLIENTS:usize=64;
    const MAX_QUEUE:usize=8;
    const MAX_CHALLENGES:usize=64;
    const CHALLENGE_TTL:Duration=Duration::from_secs(15);
    const CONNECTION_TTL:Duration=Duration::from_secs(3600);
    const MAX_GRANTS:usize=256;
    const MAX_INVITATIONS:usize=64;
    const MAX_PENDING_PER_PEER:usize=4;
    const INVITATION_TTL:Duration=Duration::from_secs(60);
    pub struct Challenge {nonce:String,peer:String,until:Instant}
    #[derive(Clone,Debug,PartialEq,Eq)]
    pub struct Handle {peer:String,epoch:String}
    struct QueuedSignal {session:String,bytes:Vec<u8>}
    struct Client {epoch:String,until:Instant,queue:VecDeque<QueuedSignal>,presence_viewers:BTreeSet<String>}
    #[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
    pub struct Invitation {pub session:String,pub initiator:String,pub responder:String}
    #[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq,Eq)]
    #[serde(rename_all="snake_case")]
    pub enum InvitationStatus {Pending,Accepted,Declined,Unavailable}
    struct PendingInvitation {details:Invitation,until:Instant,status:InvitationStatus}
    struct Grant {initiator:String,responder:String,until:Instant,next_offer:u32,next_answer:u32,offered:bool,answered:bool}
    pub struct Relay {
        allowed:BTreeSet<String>,
        pending:BTreeMap<String,Challenge>,
        clients:BTreeMap<String,Client>,
        grants:BTreeMap<String,Grant>,
        invitations:BTreeMap<String,PendingInvitation>,
        used:BTreeSet<String>,
    }
    fn auth_digest(peer:&str,nonce:&str)->io::Result<[u8;32]>{
        key(peer)?;
        let mut data=b"ShareCraft relay authentication v1\0".to_vec();
        data.extend_from_slice(&canonical::<33>(peer)?);
        data.extend_from_slice(&canonical::<32>(nonce)?);
        Ok(hash256(&data))
    }
    pub fn prove(identity:&SigningKey,nonce:&str)->io::Result<String>{
        let sig:Signature=identity.sign_prehash(&auth_digest(&public_id(identity),nonce)?)
            .map_err(|_|invalid("authentication signing failed"))?;
        Ok(STANDARD.encode(sig.to_bytes()))
    }
    impl Relay {
        pub fn new(allowed:BTreeSet<String>)->io::Result<Self>{
            if allowed.len()>MAX_CLIENTS{return Err(invalid("relay allowlist too large"));}
            for peer in &allowed{key(peer)?;}
            Ok(Self{allowed,pending:Default::default(),clients:Default::default(),grants:Default::default(),invitations:Default::default(),used:Default::default()})
        }
        pub fn sweep(&mut self){
            let now=Instant::now();
            self.pending.retain(|_,c|c.until>now);
            self.clients.retain(|_,c|c.until>now);
            let clients=&self.clients;
            self.grants.retain(|_,g|g.until>now&&clients.contains_key(&g.initiator)&&clients.contains_key(&g.responder));
            self.invitations.retain(|_,i|i.until>now&&clients.contains_key(&i.details.initiator)&&clients.contains_key(&i.details.responder));
            let grants=&self.grants;
            for client in self.clients.values_mut(){client.queue.retain(|s|grants.contains_key(&s.session));}
        }
        pub fn challenge(&mut self,peer:&str)->io::Result<String>{
            self.sweep();
            if !self.allowed.contains(peer)||self.clients.contains_key(peer)||self.pending.len()>=MAX_CHALLENGES||
                self.pending.values().any(|c|c.peer==peer){
                return Err(invalid("relay admission unavailable"));
            }
            let nonce=new_session();
            self.pending.insert(nonce.clone(),Challenge{nonce:nonce.clone(),peer:peer.into(),until:Instant::now()+CHALLENGE_TTL});
            Ok(nonce)
        }
        /// Release the challenge owned by a disconnected handshake worker.
        pub fn abandon_challenge(&mut self,nonce:&str){self.pending.remove(nonce);}
        /// Consumes challenge even when the proof is invalid.
        pub fn authenticate(&mut self,nonce:&str,proof:&str)->io::Result<Handle>{
            self.sweep();
            let c=self.pending.remove(nonce).ok_or_else(||invalid("unknown or expired challenge"))?;
            let sig=Signature::from_slice(&canonical::<64>(proof)?).map_err(|_|invalid("invalid authentication proof"))?;
            key(&c.peer)?.verify_prehash(&auth_digest(&c.peer,&c.nonce)?,&sig).map_err(|_|invalid("authentication failed"))?;
            if self.clients.contains_key(&c.peer)||self.clients.len()>=MAX_CLIENTS{return Err(invalid("relay admission unavailable"));}
            let epoch=new_session();
            self.clients.insert(c.peer.clone(),Client{epoch:epoch.clone(),until:Instant::now()+CONNECTION_TTL,queue:VecDeque::new(),presence_viewers:BTreeSet::new()});
            Ok(Handle{peer:c.peer,epoch})
        }
        fn authorized(&self,h:&Handle)->bool{
            self.clients.get(&h.peer).is_some_and(|c|c.epoch==h.epoch&&c.until>Instant::now())
        }
        /// Check the exact connection epoch and its absolute lifetime.
        pub fn check_connection(&mut self,h:&Handle)->io::Result<()>{
            self.sweep();
            if !self.authorized(h){return Err(invalid("relay connection unavailable"));}
            Ok(())
        }
        pub fn disconnect(&mut self,h:&Handle){
            if self.clients.get(&h.peer).is_some_and(|c|c.epoch==h.epoch){self.clients.remove(&h.peer);}
            self.sweep();
        }
        /// Query only explicitly supplied peer identities, never enumerate the allowlist.
        /// Unknown, unauthorized, offline and non-advertising peers are indistinguishable.
        pub fn presence(&mut self,h:&Handle,peers:&[String])->io::Result<Vec<String>>{
            self.check_connection(h)?;
            if peers.len()>32{return Err(invalid("presence query too large"));}
            let mut seen=BTreeSet::new();
            let mut online=Vec::new();
            for peer in peers{
                key(peer)?;
                if peer==&h.peer||!seen.insert(peer){return Err(invalid("invalid presence query"));}
                if self.clients.get(peer).is_some_and(|c|c.presence_viewers.contains(&h.peer)){online.push(peer.clone());}
            }
            Ok(online)
        }
        /// Presence is opt-in per authenticated connection, never persisted.
        pub fn set_presence(&mut self,h:&Handle,enabled:bool)->io::Result<()>{
            self.check_connection(h)?;
            if enabled{return Err(invalid("scoped presence viewers required"));}
            self.set_presence_viewers(h,&[])
        }
        /// Replace the connection-scoped viewer ACL atomically. Empty withdraws presence.
        /// Granting visibility does not grant transfer permission or reciprocal visibility.
        pub fn set_presence_viewers(&mut self,h:&Handle,viewers:&[String])->io::Result<()>{
            self.check_connection(h)?;
            if viewers.len()>64{return Err(invalid("presence viewer list too large"));}
            let mut next=BTreeSet::new();
            for peer in viewers{
                key(peer)?;
                if peer==&h.peer||!next.insert(peer.clone()){return Err(invalid("invalid presence viewer"));}
            }
            self.clients.get_mut(&h.peer).ok_or_else(||invalid("relay connection unavailable"))?.presence_viewers=next;
            Ok(())
        }
        /// Authenticated initiator requests a fresh server-generated session.
        /// No grant is created until the intended receiver explicitly accepts.
        pub fn invite(&mut self,sender:&Handle,receiver:&str)->io::Result<Invitation>{
            self.sweep();
            if !self.authorized(sender)||sender.peer==receiver||!self.clients.contains_key(receiver)||
                self.invitations.len()>=MAX_INVITATIONS||self.used.len()>=MAX_SESSION_IDS||
                self.invitations.values().filter(|i|i.details.initiator==sender.peer).count()>=MAX_PENDING_PER_PEER||
                self.invitations.values().filter(|i|i.details.responder==receiver).count()>=MAX_PENDING_PER_PEER{
                return Err(invalid("invitation unavailable"));
            }
            let session=new_session();
            if !self.used.insert(session.clone()){return Err(invalid("session collision"));}
            let details=Invitation{session:session.clone(),initiator:sender.peer.clone(),responder:receiver.into()};
            self.invitations.insert(session,PendingInvitation{details:details.clone(),until:Instant::now()+INVITATION_TTL,status:InvitationStatus::Pending});
            Ok(details)
        }
        pub fn invitations(&mut self,receiver:&Handle)->io::Result<Vec<Invitation>>{
            self.sweep();
            if !self.authorized(receiver){return Err(invalid("relay connection unavailable"));}
            Ok(self.invitations.values().filter(|i|i.details.responder==receiver.peer&&i.status==InvitationStatus::Pending).map(|i|i.details.clone()).collect())
        }
        /// Only the exact authenticated recipient can decide. A decision is final.
        pub fn decide(&mut self,receiver:&Handle,id:&str,accept:bool)->io::Result<()>{
            self.sweep();
            if !self.authorized(receiver){return Err(invalid("relay connection unavailable"));}
            let invitation=self.invitations.get_mut(id).ok_or_else(||invalid("invitation unavailable"))?;
            if invitation.details.responder!=receiver.peer||invitation.status!=InvitationStatus::Pending{
                return Err(invalid("invitation unavailable"));
            }
            if accept{
                if self.grants.len()>=MAX_GRANTS{return Err(invalid("relay grant unavailable"));}
                self.grants.insert(id.into(),Grant{initiator:invitation.details.initiator.clone(),responder:receiver.peer.clone(),until:Instant::now()+SESSION_LIFETIME,next_offer:0,next_answer:0,offered:false,answered:false});
                invitation.status=InvitationStatus::Accepted;
                invitation.until=Instant::now()+SESSION_LIFETIME;
            }else{invitation.status=InvitationStatus::Declined;}
            Ok(())
        }
        pub fn invitation_status(&mut self,sender:&Handle,id:&str)->io::Result<InvitationStatus>{
            self.sweep();
            if !self.authorized(sender){return Err(invalid("relay connection unavailable"));}
            Ok(self.invitations.get(id).filter(|i|i.details.initiator==sender.peer).map_or(InvitationStatus::Unavailable,|i|i.status))
        }
        /// Receiver explicitly grants a fresh session ID to an online initiator.
        /// The adapter must obtain this grant from the authenticated receiver,
        /// not infer consent from presence or allowlist membership.
        pub fn grant(&mut self,receiver:&Handle,initiator:&str,id:&str)->io::Result<()>{
            self.sweep();canonical::<32>(id)?;
            if !self.authorized(receiver)||receiver.peer==initiator||!self.clients.contains_key(initiator)||
                self.used.contains(id)||self.used.len()>=MAX_SESSION_IDS||self.grants.len()>=MAX_GRANTS{
                return Err(invalid("relay grant unavailable"));
            }
            self.used.insert(id.into());
            self.grants.insert(id.into(),Grant{initiator:initiator.into(),responder:receiver.peer.clone(),until:Instant::now()+SESSION_LIFETIME,next_offer:0,next_answer:0,offered:false,answered:false});
            Ok(())
        }
        /// Verify the authenticated sender, exact granted pair and next sequence
        /// before enqueuing. Queue-full never consumes sequence state.
        pub fn route(&mut self,sender:&Handle,bytes:&[u8])->io::Result<()>{
            self.sweep();
            if !self.authorized(sender)||bytes.len()>MAX_SIGNAL{return Err(invalid("relay route unavailable"));}
            let raw:Signal=serde_json::from_slice(bytes).map_err(|_|invalid("invalid signaling JSON"))?;
            let grant=self.grants.get_mut(&raw.session).ok_or_else(||invalid("no active relay grant"))?;
            let initiating=sender.peer==grant.initiator;
            let (target,next)=if initiating{(&grant.responder,grant.next_offer)}else if sender.peer==grant.responder{(&grant.initiator,grant.next_answer)}else{return Err(invalid("wrong relay sender"));};
            if next>=MAX_SIGNALS{return Err(invalid("relay message limit"));}
            let s=Signal::parse_verified(bytes,target,&sender.peer,&raw.session,next)?;
            let ok=match s.kind{Kind::Offer=>initiating&&!grant.offered,Kind::Answer=>!initiating&&grant.offered&&!grant.answered,Kind::Ice=>grant.offered&&(initiating||grant.answered)};
            if !ok{return Err(invalid("invalid relay transition"));}
            let client=self.clients.get_mut(target).ok_or_else(||invalid("recipient unavailable"))?;
            if client.queue.len()>=MAX_QUEUE{return Err(io::Error::new(io::ErrorKind::WouldBlock,"recipient queue full"));}
            client.queue.push_back(QueuedSignal{session:raw.session.clone(),bytes:bytes.to_vec()});
            match s.kind{Kind::Offer=>grant.offered=true,Kind::Answer=>grant.answered=true,Kind::Ice=>{}}
            if initiating{grant.next_offer+=1;}else{grant.next_answer+=1;}
            Ok(())
        }
        pub fn receive(&mut self,h:&Handle)->io::Result<Option<Vec<u8>>>{
            self.sweep();
            if !self.authorized(h){return Err(invalid("relay connection unavailable"));}
            Ok(self.clients.get_mut(&h.peer).unwrap().queue.pop_front().map(|s|s.bytes))
        }
    }
    #[cfg(test)]
    mod tests{
        use super::*;
        fn login(relay:&mut Relay,k:&SigningKey)->Handle{
            let n=relay.challenge(&public_id(k)).unwrap();
            let proof=prove(k,&n).unwrap();
            let h=relay.authenticate(&n,&proof).unwrap();
            assert!(relay.authenticate(&n,&proof).is_err());h
        }
        #[test]fn authorization_and_routing(){
            let a=crate::identity();let b=crate::identity();let c=crate::identity();
            let mut r=Relay::new([public_id(&a),public_id(&b)].into_iter().collect()).unwrap();
            assert!(r.challenge(&public_id(&c)).is_err());
            let x=login(&mut r,&a);let y=login(&mut r,&b);
            let id=new_session();
            let offer=Signal::sign(&a,public_id(&b),id.clone(),0,Kind::Offer,"offer".into()).unwrap().encode().unwrap();
            assert!(r.route(&x,&offer).is_err());
            r.grant(&y,&public_id(&a),&id).unwrap();
            assert!(r.route(&y,&offer).is_err());
            r.route(&x,&offer).unwrap();assert!(r.route(&x,&offer).is_err());
            assert_eq!(r.receive(&y).unwrap(),Some(offer));
            assert!(r.receive(&x).unwrap().is_none());
            r.disconnect(&x);let replacement=login(&mut r,&a);
            assert!(r.receive(&x).is_err());
            assert!(r.grant(&y,&public_id(&a),&id).is_err());
            assert!(r.receive(&replacement).unwrap().is_none());
        }
        #[test]fn invitation_requires_receiver_decision(){
            let a=crate::identity();let b=crate::identity();let c=crate::identity();
            let mut r=Relay::new([public_id(&a),public_id(&b),public_id(&c)].into_iter().collect()).unwrap();
            let x=login(&mut r,&a);let y=login(&mut r,&b);let z=login(&mut r,&c);
            let invitation=r.invite(&x,&public_id(&b)).unwrap();
            let id=invitation.session.clone();
            assert_eq!(r.invitations(&y).unwrap(),vec![invitation]);
            assert!(r.invitations(&z).unwrap().is_empty());
            assert_eq!(r.invitation_status(&z,&id).unwrap(),InvitationStatus::Unavailable);
            assert!(r.decide(&x,&id,true).is_err());assert!(r.decide(&z,&id,true).is_err());
            let offer=Signal::sign(&a,public_id(&b),id.clone(),0,Kind::Offer,"offer".into()).unwrap().encode().unwrap();
            assert!(r.route(&x,&offer).is_err());
            r.decide(&y,&id,true).unwrap();
            assert_eq!(r.invitation_status(&x,&id).unwrap(),InvitationStatus::Accepted);
            assert!(r.decide(&y,&id,false).is_err());
            r.route(&x,&offer).unwrap();
            assert_eq!(r.receive(&y).unwrap(),Some(offer));
            let rejected=r.invite(&x,&public_id(&b)).unwrap().session;
            r.decide(&y,&rejected,false).unwrap();
            assert_eq!(r.invitation_status(&x,&rejected).unwrap(),InvitationStatus::Declined);
            assert!(r.decide(&y,&rejected,true).is_err());
            let expired=r.invite(&x,&public_id(&b)).unwrap().session;
            r.invitations.get_mut(&expired).unwrap().until=Instant::now();
            assert_eq!(r.invitation_status(&x,&expired).unwrap(),InvitationStatus::Unavailable);
            assert!(r.decide(&y,&expired,true).is_err());
            assert!(r.grant(&y,&public_id(&a),&expired).is_err());
        }
        #[test]fn invitation_capacity_and_disconnect(){
            let a=crate::identity();let b=crate::identity();
            let mut r=Relay::new([public_id(&a),public_id(&b)].into_iter().collect()).unwrap();
            let x=login(&mut r,&a);let y=login(&mut r,&b);
            let mut ids=Vec::new();
            for _ in 0..MAX_PENDING_PER_PEER{ids.push(r.invite(&x,&public_id(&b)).unwrap().session);}
            assert!(r.invite(&x,&public_id(&b)).is_err());
            r.disconnect(&y);
            assert_eq!(r.invitation_status(&x,&ids[0]).unwrap(),InvitationStatus::Unavailable);
            let new_y=login(&mut r,&b);
            assert!(r.decide(&new_y,&ids[0],true).is_err());
        }
        #[test]fn expired_connection_cannot_ping_or_remove_replacement(){
            let a=crate::identity();let b=crate::identity();
            let mut r=Relay::new([public_id(&a),public_id(&b)].into_iter().collect()).unwrap();
            let x=login(&mut r,&a);let y=login(&mut r,&b);
            r.check_connection(&x).unwrap();
            let id=new_session();r.grant(&y,&public_id(&a),&id).unwrap();
            r.clients.get_mut(&x.peer).unwrap().until=Instant::now();
            assert!(r.check_connection(&x).is_err());
            assert!(!r.grants.contains_key(&id));
            let replacement=login(&mut r,&a);
            r.disconnect(&x);
            assert!(r.check_connection(&replacement).is_ok());
        }
        #[test]fn abandoned_challenge_releases_identity(){
            let k=crate::identity();let peer=public_id(&k);
            let mut r=Relay::new([peer.clone()].into_iter().collect()).unwrap();
            let nonce=r.challenge(&peer).unwrap();
            assert!(r.challenge(&peer).is_err());
            r.abandon_challenge(&nonce);
            let fresh=r.challenge(&peer).unwrap();
            assert_ne!(nonce,fresh);
            assert!(r.authenticate(&nonce,&prove(&k,&nonce).unwrap()).is_err());
            assert!(r.authenticate(&fresh,&prove(&k,&fresh).unwrap()).is_ok());
        }
        #[test]fn disconnected_or_expired_grants_purge_queued_messages(){
            let a=crate::identity();let b=crate::identity();
            let mut r=Relay::new([public_id(&a),public_id(&b)].into_iter().collect()).unwrap();
            let x=login(&mut r,&a);let y=login(&mut r,&b);
            let id=new_session();r.grant(&y,&public_id(&a),&id).unwrap();
            let offer=Signal::sign(&a,public_id(&b),id.clone(),0,Kind::Offer,"offer".into()).unwrap().encode().unwrap();
            r.route(&x,&offer).unwrap();
            r.grants.get_mut(&id).unwrap().until=Instant::now();
            assert!(r.receive(&y).unwrap().is_none());
            let next=new_session();r.grant(&y,&public_id(&a),&next).unwrap();
            let offer=Signal::sign(&a,public_id(&b),next,0,Kind::Offer,"fresh".into()).unwrap().encode().unwrap();
            r.route(&x,&offer).unwrap();r.disconnect(&x);
            assert!(r.receive(&y).unwrap().is_none());
        }
        #[test]fn queue_backpressure_does_not_consume_sequence(){
            let a=crate::identity();let b=crate::identity();
            let mut r=Relay::new([public_id(&a),public_id(&b)].into_iter().collect()).unwrap();
            let x=login(&mut r,&a);let y=login(&mut r,&b);let id=new_session();
            r.grant(&y,&public_id(&a),&id).unwrap();
            for i in 0..MAX_QUEUE{
                let s=Signal::sign(&a,public_id(&b),id.clone(),i as u32,if i==0{Kind::Offer}else{Kind::Ice},"payload".into()).unwrap().encode().unwrap();
                r.route(&x,&s).unwrap();
            }
            let s=Signal::sign(&a,public_id(&b),id,MAX_QUEUE as u32,Kind::Ice,"next".into()).unwrap().encode().unwrap();
            assert_eq!(r.route(&x,&s).unwrap_err().kind(),io::ErrorKind::WouldBlock);
            r.receive(&y).unwrap();r.route(&x,&s).unwrap();
        }
    }
}
