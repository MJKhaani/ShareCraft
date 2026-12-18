//! Experimental loopback-only signaling server. Never expose via a proxy.
use sharecraft::signaling::{relay::{Relay,Handle,Invitation,InvitationStatus},MAX_SIGNAL};
use serde::{Deserialize,Serialize};
use std::{collections::BTreeSet,fs,io::{self,Read,Write},net::{SocketAddr,TcpListener,TcpStream},sync::{Arc,Mutex,atomic::{AtomicUsize,Ordering}},thread,time::{Duration,Instant}};
const FRAME_LIMIT:usize=MAX_SIGNAL*2+4096;
const MAX_CONNECTIONS:usize=64;
const AUTH_TIME:Duration=Duration::from_secs(15);
const REQUEST_TIME:Duration=Duration::from_secs(10);
const IDLE_TIME:Duration=Duration::from_secs(60);
const CONNECTION_TIME:Duration=Duration::from_secs(3600);
fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"invalid signaling request")}
#[derive(Serialize,Deserialize)]
#[serde(tag="op",rename_all="snake_case",deny_unknown_fields)]
enum Request{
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
}
#[derive(Serialize,Deserialize)]
#[serde(tag="op",rename_all="snake_case")]
enum Reply{
    Challenge{nonce:String},
    Ok,
    Message{signal:serde_json::Value},
    Empty,
    Invitation{invitation:Invitation},
    Invitations{invitations:Vec<Invitation>},
    InvitationStatus{status:InvitationStatus},
    Error{code:String},
}
fn read_exact_until(stream:&mut TcpStream,mut output:&mut [u8],until:Instant)->io::Result<()>{
    while !output.is_empty(){
        let left=until.saturating_duration_since(Instant::now());
        if left.is_zero(){return Err(io::ErrorKind::TimedOut.into());}
        stream.set_read_timeout(Some(left))?;
        match stream.read(output){
            Ok(0)=>return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n)=>output=&mut output[n..],
            Err(e) if e.kind()==io::ErrorKind::Interrupted=>{},
            Err(e)=>return Err(e),
        }
    }
    Ok(())
}
fn read_frame<T:for<'de>Deserialize<'de>>(stream:&mut TcpStream,until:Instant)->io::Result<T>{
    let mut len=[0;4];read_exact_until(stream,&mut len,until)?;
    let size=u32::from_be_bytes(len) as usize;
    if size==0||size>FRAME_LIMIT{return Err(invalid());}
    let mut data=vec![0;size];read_exact_until(stream,&mut data,until)?;
    serde_json::from_slice(&data).map_err(|_|invalid())
}
fn write_frame<T:Serialize>(stream:&mut TcpStream,value:&T)->io::Result<()>{
    let data=serde_json::to_vec(value).map_err(|_|invalid())?;
    if data.len()>FRAME_LIMIT{return Err(invalid());}
    let until=Instant::now()+REQUEST_TIME;
    let header=(data.len() as u32).to_be_bytes();
    for mut chunk in [header.as_slice(),data.as_slice()]{
        while !chunk.is_empty(){
            let left=until.saturating_duration_since(Instant::now());
            if left.is_zero(){return Err(io::ErrorKind::TimedOut.into());}
            stream.set_write_timeout(Some(left))?;
            match stream.write(chunk){
                Ok(0)=>return Err(io::ErrorKind::WriteZero.into()),
                Ok(n)=>chunk=&chunk[n..],
                Err(e) if e.kind()==io::ErrorKind::Interrupted=>{},
                Err(e)=>return Err(e),
            }
        }
    }
    Ok(())
}
type Shared=Arc<Mutex<Relay>>;
fn lock(shared:&Shared)->io::Result<std::sync::MutexGuard<'_,Relay>>{
    shared.lock().map_err(|_|io::Error::other("relay unavailable"))
}
struct Login {relay:Shared,handle:Handle}
impl Drop for Login{
    fn drop(&mut self){if let Ok(mut r)=self.relay.lock(){r.disconnect(&self.handle);}}
}
fn authenticate(stream:&mut TcpStream,relay:&Shared)->io::Result<Login>{
    let until=Instant::now()+AUTH_TIME;
    let Request::Hello{peer}=read_frame(stream,until)? else{return Err(invalid());};
    let nonce=lock(relay)?.challenge(&peer)?;
    write_frame(stream,&Reply::Challenge{nonce:nonce.clone()})?;
    let Request::Authenticate{proof}=read_frame(stream,until)? else{return Err(invalid());};
    let handle=lock(relay)?.authenticate(&nonce,&proof)?;
    let login=Login{relay:relay.clone(),handle};
    write_frame(stream,&Reply::Ok)?;
    Ok(login)
}
fn dispatch(login:&Login,request:Request)->io::Result<Reply>{
    let mut r=lock(&login.relay)?;
    match request{
        Request::Invite{receiver}=>Ok(Reply::Invitation{invitation:r.invite(&login.handle,&receiver)?}),
        Request::Invitations=>Ok(Reply::Invitations{invitations:r.invitations(&login.handle)?}),
        Request::Decide{session,accept}=>{r.decide(&login.handle,&session,accept)?;Ok(Reply::Ok)}
        Request::InvitationStatus{session}=>Ok(Reply::InvitationStatus{status:r.invitation_status(&login.handle,&session)?}),
        Request::Grant{initiator,session}=>{r.grant(&login.handle,&initiator,&session)?;Ok(Reply::Ok)}
        Request::Route{signal}=>{
            let data=serde_json::to_vec(&signal).map_err(|_|invalid())?;
            r.route(&login.handle,&data)?;Ok(Reply::Ok)
        }
        Request::Receive=>match r.receive(&login.handle)?{
            Some(data)=>Ok(Reply::Message{signal:serde_json::from_slice(&data).map_err(|_|invalid())?}),
            None=>Ok(Reply::Empty),
        },
        Request::Ping=>Ok(Reply::Ok),
        _=>Err(invalid()),
    }
}
fn serve(mut stream:TcpStream,relay:Shared)->io::Result<()>{
    stream.set_nodelay(true)?;
    let login=authenticate(&mut stream,&relay)?;
    let until=Instant::now()+CONNECTION_TIME;
    let mut window=Instant::now();let mut requests=0;
    loop{
        if Instant::now()>=until{return Ok(());}
        let request=read_frame(&mut stream,until.min(Instant::now()+IDLE_TIME))?;
        if window.elapsed()>=Duration::from_secs(1){window=Instant::now();requests=0;}
        requests+=1;
        if requests>32{return Err(invalid());}
        let reply=match dispatch(&login,request){
            Ok(reply)=>reply,
            Err(e)=>Reply::Error{code:if e.kind()==io::ErrorKind::WouldBlock{"queue_full"}else{"rejected"}.into()},
        };
        write_frame(&mut stream,&reply)?;
    }
}
struct Slot(Arc<AtomicUsize>);
impl Drop for Slot{fn drop(&mut self){self.0.fetch_sub(1,Ordering::AcqRel);}}
fn bind_loopback(address:SocketAddr)->io::Result<TcpListener>{
    if !address.ip().is_loopback(){return Err(io::Error::other("experimental server requires loopback address"));}
    TcpListener::bind(address)
}
fn run()->io::Result<()>{
    let args:Vec<_>=std::env::args().collect();
    if args.len()!=4||args[1]!="--local-test"{
        return Err(io::Error::other("Usage: sharecraft-signaling --local-test 127.0.0.1:52639 ALLOWLIST.json"));
    }
    let address:SocketAddr=args[2].parse().map_err(|_|invalid())?;
    let mut data=Vec::new();fs::File::open(&args[3])?.take(8193).read_to_end(&mut data)?;
    if data.len()>8192{return Err(invalid());}
    let allowed:BTreeSet<String>=serde_json::from_slice(&data).map_err(|_|invalid())?;
    let relay=Arc::new(Mutex::new(Relay::new(allowed)?));
    let listener=bind_loopback(address)?;
    let active=Arc::new(AtomicUsize::new(0));
    eprintln!("Experimental local-only signaling service listening on {}. No TLS. Do not proxy or expose.",listener.local_addr()?);
    for incoming in listener.incoming(){
        let stream=incoming?;
        if active.load(Ordering::Acquire)>=MAX_CONNECTIONS{drop(stream);continue;}
        active.fetch_add(1,Ordering::AcqRel);
        let slot=Slot(active.clone());let shared=relay.clone();
        if thread::Builder::new().name("signaling-connection".into()).spawn(move||{
            let _slot=slot;let _=serve(stream,shared);
        }).is_err(){eprintln!("Signaling connection worker unavailable.");}
    }
    Ok(())
}
fn main(){if let Err(e)=run(){eprintln!("ShareCraft signaling: {e}");std::process::exit(1);}}
#[cfg(test)]
mod tests{
    use super::*;
    use sharecraft::{identity,public_id,signaling::{Kind,Signal,relay::prove}};
    use k256::ecdsa::SigningKey;
    fn connect(address:SocketAddr,key:&SigningKey)->TcpStream{
        let mut s=TcpStream::connect(address).unwrap();
        write_frame(&mut s,&Request::Hello{peer:public_id(key)}).unwrap();
        let Reply::Challenge{nonce}=read_frame(&mut s,Instant::now()+AUTH_TIME).unwrap() else{panic!("challenge expected")};
        write_frame(&mut s,&Request::Authenticate{proof:prove(key,&nonce).unwrap()}).unwrap();
        assert!(matches!(read_frame::<Reply>(&mut s,Instant::now()+AUTH_TIME).unwrap(),Reply::Ok));s
    }
    fn request(s:&mut TcpStream,r:Request)->Reply{
        write_frame(s,&r).unwrap();read_frame(s,Instant::now()+REQUEST_TIME).unwrap()
    }
    #[test]fn loopback_authenticated_route(){
        let a=identity();let b=identity();
        let shared=Arc::new(Mutex::new(Relay::new([public_id(&a),public_id(&b)].into_iter().collect()).unwrap()));
        let listener=bind_loopback("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr=listener.local_addr().unwrap();
        let server=thread::spawn(move||{
            let mut threads=Vec::new();
            for _ in 0..2{
                let (s,_)=listener.accept().unwrap();let r=shared.clone();
                threads.push(thread::spawn(move||{let _=serve(s,r);}));
            }
            for t in threads{t.join().unwrap();}
        });
        let mut x=connect(addr,&a);let mut y=connect(addr,&b);
        let Reply::Invitation{invitation}=request(&mut x,Request::Invite{receiver:public_id(&b)}) else{panic!("invitation expected")};
        let id=invitation.session.clone();
        assert!(matches!(request(&mut y,Request::Invitations),Reply::Invitations{invitations} if invitations==vec![invitation]));
        assert!(matches!(request(&mut x,Request::InvitationStatus{session:id.clone()}),Reply::InvitationStatus{status:InvitationStatus::Pending}));
        assert!(matches!(request(&mut y,Request::Decide{session:id.clone(),accept:true}),Reply::Ok));
        assert!(matches!(request(&mut x,Request::InvitationStatus{session:id.clone()}),Reply::InvitationStatus{status:InvitationStatus::Accepted}));
        let signal=Signal::sign(&a,public_id(&b),id.clone(),0,Kind::Offer,"test offer".into()).unwrap();
        assert!(matches!(request(&mut x,Request::Route{signal:serde_json::to_value(signal).unwrap()}),Reply::Ok));
        let Reply::Message{signal}=request(&mut y,Request::Receive) else{panic!("message expected")};
        assert!(Signal::parse_verified(&serde_json::to_vec(&signal).unwrap(),&public_id(&b),&public_id(&a),&id,0).is_ok());
        drop(x);drop(y);server.join().unwrap();
    }
    #[test]fn rejects_public_bind(){
        assert!(bind_loopback("0.0.0.0:0".parse().unwrap()).is_err());
        assert!(bind_loopback("[::]:0".parse().unwrap()).is_err());
    }
    #[test]fn oversized_frame_rejected(){
        let listener=bind_loopback("127.0.0.1:0".parse().unwrap()).unwrap();
        let mut c=TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut s,_)=listener.accept().unwrap();
        c.write_all(&((FRAME_LIMIT+1) as u32).to_be_bytes()).unwrap();
        assert!(read_frame::<Request>(&mut s,Instant::now()+REQUEST_TIME).is_err());
    }
}
