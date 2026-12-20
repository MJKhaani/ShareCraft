//! Shared bounded local-test signaling wire format.
use crate::signaling::{relay::{Invitation,InvitationStatus},MAX_SIGNAL};
use serde::{Deserialize,Serialize};
use std::{io::{self,Read,Write},net::TcpStream,time::{Duration,Instant}};
pub const FRAME_LIMIT:usize=MAX_SIGNAL*2+4096;
pub const REQUEST_TIME:Duration=Duration::from_secs(10);
fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"invalid signaling request")}
#[derive(Serialize,Deserialize)]
#[serde(tag="op",rename_all="snake_case",deny_unknown_fields)]
pub enum Request{
    Hello{peer:String},
    Authenticate{proof:String},
    Grant{initiator:String,session:String},
    Invite{receiver:String},
    Invitations,
    Decide{session:String,accept:bool},
    InvitationStatus{session:String},
    Route{signal:serde_json::Value},
    Receive,
    Ping,
    SetPresence{enabled:bool},
    SetPresenceViewers{viewers:Vec<String>},
    Presence{peers:Vec<String>},
}
#[derive(Serialize,Deserialize)]
#[serde(tag="op",rename_all="snake_case")]
pub enum Reply{
    Challenge{nonce:String},
    Ok,
    Message{signal:serde_json::Value},
    Empty,
    Invitation{invitation:Invitation},
    Invitations{invitations:Vec<Invitation>},
    InvitationStatus{status:InvitationStatus},
    Error{code:String},
    Presence{online:Vec<String>},
}
fn read_exact_until(stream:&mut impl Wire,mut output:&mut [u8],until:Instant)->io::Result<()>{
    while !output.is_empty(){
        let left=until.saturating_duration_since(Instant::now());
        if left.is_zero(){return Err(io::ErrorKind::TimedOut.into());}
        stream.deadline(until)?;
        match stream.read(output){
            Ok(0)=>return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n)=>output=&mut output[n..],
            Err(e) if e.kind()==io::ErrorKind::Interrupted=>{},
            Err(e)=>return Err(e),
        }
    }
    Ok(())
}
pub fn read_frame<T:for<'de>Deserialize<'de>>(stream:&mut impl Wire,until:Instant)->io::Result<T>{
    let mut len=[0;4];read_exact_until(stream,&mut len,until)?;
    let size=u32::from_be_bytes(len) as usize;
    if size==0||size>FRAME_LIMIT{return Err(invalid());}
    let mut data=vec![0;size];read_exact_until(stream,&mut data,until)?;
    serde_json::from_slice(&data).map_err(|_|invalid())
}
pub fn write_frame<T:Serialize>(stream:&mut impl Wire,value:&T)->io::Result<()>{
    let data=serde_json::to_vec(value).map_err(|_|invalid())?;
    if data.len()>FRAME_LIMIT{return Err(invalid());}
    let until=Instant::now()+REQUEST_TIME;
    let header=(data.len() as u32).to_be_bytes();
    for mut chunk in [header.as_slice(),data.as_slice()]{
        while !chunk.is_empty(){
            let left=until.saturating_duration_since(Instant::now());
            if left.is_zero(){return Err(io::ErrorKind::TimedOut.into());}
            stream.deadline(until)?;
            match stream.write(chunk){
                Ok(0)=>return Err(io::ErrorKind::WriteZero.into()),
                Ok(n)=>chunk=&chunk[n..],
                Err(e) if e.kind()==io::ErrorKind::Interrupted=>{},
                Err(e)=>return Err(e),
            }
        }
    }
    stream.deadline(until)?;
    stream.flush()?;
    Ok(())
}

/// Both directions share one absolute deadline. TLS implementations must
/// enforce it at every underlying socket operation, including handshake I/O.
pub trait Wire:Read+Write{
    fn deadline(&mut self,until:Instant)->io::Result<()>;
}
impl Wire for TcpStream{
    fn deadline(&mut self,until:Instant)->io::Result<()>{
        let left=until.saturating_duration_since(Instant::now());
        if left.is_zero(){return Err(io::ErrorKind::TimedOut.into());}
        self.set_read_timeout(Some(left))?;self.set_write_timeout(Some(left))
    }
}
impl Wire for Box<dyn Wire+Send>{
    fn deadline(&mut self,until:Instant)->io::Result<()>{(**self).deadline(until)}
}
