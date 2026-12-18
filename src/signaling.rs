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
