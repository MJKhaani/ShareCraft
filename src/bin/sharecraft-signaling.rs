//! Experimental signaling server. Network mode requires direct TLS and an allowlist.
use sharecraft::signaling::relay::{Relay,Handle};
use std::{collections::{BTreeMap,BTreeSet},fs,io::{self,Read},net::{IpAddr,SocketAddr,TcpListener,TcpStream},sync::{Arc,Mutex},thread,time::{Duration,Instant}};
use sharecraft::signaling_wire::{Request,Reply,read_frame,write_frame,Wire};
const MAX_CONNECTIONS:usize=64;
const AUTH_TIME:Duration=Duration::from_secs(15);
const IDLE_TIME:Duration=Duration::from_secs(60);
const CONNECTION_TIME:Duration=Duration::from_secs(3600);
fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"invalid signaling request")}
type Shared=Arc<Mutex<Relay>>;
fn lock(shared:&Shared)->io::Result<std::sync::MutexGuard<'_,Relay>>{
    shared.lock().map_err(|_|io::Error::other("relay unavailable"))
}
struct Login {relay:Shared,handle:Handle}
impl Drop for Login{
    fn drop(&mut self){if let Ok(mut r)=self.relay.lock(){r.disconnect(&self.handle);}}
}
struct PendingAuth{relay:Shared,nonce:String}
impl Drop for PendingAuth{
    fn drop(&mut self){if let Ok(mut r)=self.relay.lock(){r.abandon_challenge(&self.nonce);}}
}
fn authenticate(stream:&mut impl Wire,relay:&Shared)->io::Result<Login>{
    let until=Instant::now()+AUTH_TIME;
    let Request::Hello{peer}=read_frame(stream,until)? else{return Err(invalid());};
    let nonce=lock(relay)?.challenge(&peer)?;
    let _pending=PendingAuth{relay:relay.clone(),nonce:nonce.clone()};
    write_frame(stream,&Reply::Challenge{nonce:nonce.clone()})?;
    let Request::Authenticate{proof}=read_frame(stream,until)? else{return Err(invalid());};
    let handle=lock(relay)?.authenticate(&nonce,&proof)?;
    let login=Login{relay:relay.clone(),handle};
    write_frame(stream,&Reply::Ok)?;
    Ok(login)
}
fn dispatch(login:&Login,request:Request,manual_grants:bool)->io::Result<Reply>{
    let mut r=lock(&login.relay)?;
    r.check_connection(&login.handle)?;
    match request{
        Request::Invite{receiver}=>Ok(Reply::Invitation{invitation:r.invite(&login.handle,&receiver)?}),
        Request::Invitations=>Ok(Reply::Invitations{invitations:r.invitations(&login.handle)?}),
        Request::Decide{session,accept}=>{r.decide(&login.handle,&session,accept)?;Ok(Reply::Ok)}
        Request::InvitationStatus{session}=>Ok(Reply::InvitationStatus{status:r.invitation_status(&login.handle,&session)?}),
        Request::Grant{initiator,session} if manual_grants=>{r.grant(&login.handle,&initiator,&session)?;Ok(Reply::Ok)}
        Request::Route{signal}=>{
            let data=serde_json::to_vec(&signal).map_err(|_|invalid())?;
            r.route(&login.handle,&data)?;Ok(Reply::Ok)
        }
        Request::Receive=>match r.receive(&login.handle)?{
            Some(data)=>Ok(Reply::Message{signal:serde_json::from_slice(&data).map_err(|_|invalid())?}),
            None=>Ok(Reply::Empty),
        },
        Request::Ping=>Ok(Reply::Ok),
        Request::SetPresence{enabled}=>{r.set_presence(&login.handle,enabled)?;Ok(Reply::Ok)}
        Request::SetPresenceViewers{viewers}=>{r.set_presence_viewers(&login.handle,&viewers)?;Ok(Reply::Ok)}
        Request::Presence{peers}=>Ok(Reply::Presence{online:r.presence(&login.handle,&peers)?}),
        _=>Err(invalid()),
    }
}
fn serve(stream:impl Wire,relay:Shared)->io::Result<()>{serve_mode(stream,relay,true)}
fn serve_mode(mut stream:impl Wire,relay:Shared,manual_grants:bool)->io::Result<()>{
    let login=authenticate(&mut stream,&relay)?;
    let until=Instant::now()+CONNECTION_TIME;
    let mut window=Instant::now();let mut requests=0;
    loop{
        if Instant::now()>=until{return Ok(());}
        let request=read_frame(&mut stream,until.min(Instant::now()+IDLE_TIME))?;
        if window.elapsed()>=Duration::from_secs(1){window=Instant::now();requests=0;}
        requests+=1;
        if requests>32{return Err(invalid());}
        let reply=match dispatch(&login,request,manual_grants){
            Ok(reply)=>reply,
            Err(e)=>Reply::Error{code:if e.kind()==io::ErrorKind::WouldBlock{"queue_full"}else{"rejected"}.into()},
        };
        write_frame(&mut stream,&reply)?;
    }
}
const MAX_PER_IP:usize=8;
#[derive(Default)]
struct Admission{active:usize,by_ip:BTreeMap<IpAddr,usize>}
struct Slot{admission:Arc<Mutex<Admission>>,ip:IpAddr}
impl Slot{
    fn acquire(admission:&Arc<Mutex<Admission>>,ip:IpAddr)->Option<Self>{
        let ip=match ip{IpAddr::V6(v)=>v.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),_=>ip};
        let mut state=admission.lock().ok()?;
        if state.active>=MAX_CONNECTIONS||state.by_ip.get(&ip).copied().unwrap_or(0)>=MAX_PER_IP{return None;}
        state.active+=1;
        *state.by_ip.entry(ip).or_default()+=1;
        Some(Self{admission:admission.clone(),ip})
    }
}
impl Drop for Slot{
    fn drop(&mut self){
        if let Ok(mut state)=self.admission.lock(){
            state.active-=1;
            if let Some(count)=state.by_ip.get_mut(&self.ip){
                *count-=1;
                if *count==0{state.by_ip.remove(&self.ip);}
            }
        }
    }
}
struct AttemptBudget{tokens:u32,refilled:Instant,rate:u32}
impl AttemptBudget{
    fn new(now:Instant)->Self{Self{tokens:32,refilled:now,rate:16}}
    fn allow(&mut self,now:Instant)->bool{
        let elapsed=now.saturating_duration_since(self.refilled).as_secs();
        if elapsed>0{
            self.tokens=(u64::from(self.tokens)+elapsed.saturating_mul(self.rate as u64)).min(2*self.rate as u64) as u32;
            self.refilled=now;
        }
        if self.tokens==0{return false;}
        self.tokens-=1;true
    }
}
fn bind_network(address:SocketAddr)->io::Result<TcpListener>{
    // First network deployment milestone is restricted to a specific private
    // interface, not wildcard or public Internet exposure.
    let private=match address.ip(){
        IpAddr::V4(ip)=>ip.is_private(),
        IpAddr::V6(ip)=>ip.is_unique_local(),
    };
    if !private||address.port()==0{return Err(io::Error::new(io::ErrorKind::InvalidInput,"network TLS mode requires a specific private interface and nonzero port"));}
    TcpListener::bind(address)
}
fn bind_loopback(address:SocketAddr)->io::Result<TcpListener>{
    if !address.ip().is_loopback(){return Err(io::Error::other("experimental server requires loopback address"));}
    TcpListener::bind(address)
}
fn run()->io::Result<()>{
    let args:Vec<_>=std::env::args().collect();
    #[cfg(feature="signaling-tls")]
    let lan=(5..=20).contains(&args.len())&&args[1]=="--lan";
    #[cfg(not(feature="signaling-tls"))]
    let lan=false;
    let local=args.len()==4&&args[1]=="--local-test";
    #[cfg(feature="signaling-tls")]
    let tls=lan||(6..=21).contains(&args.len())&&matches!(args[1].as_str(),"--tls-test"|"--tls-private");
    #[cfg(not(feature="signaling-tls"))]
    let tls=false;
    let network=lan||tls&&args.get(1).is_some_and(|a|a=="--tls-private");
    if !local&&!tls{
        return Err(io::Error::other("Usage: sharecraft-signaling --lan POLICY.json CERT.der KEY.pk8 [CHAIN.der ...] or --local-test 127.0.0.1:52639 ALLOWLIST.json (TLS feature: --tls-test or --tls-private ADDRESS ALLOWLIST.json CERT.der KEY.pk8 [CHAIN.der ...])"));
    }

    let mut data=Vec::new();fs::File::open(&args[if lan{2}else{3}])?.take(8193).read_to_end(&mut data)?;
    if data.len()>8192{return Err(invalid());}
    #[cfg(feature="signaling-tls")]
    let mut directory=None;
    let (address,allowed)=if lan{
        #[cfg(feature="signaling-tls")]
        {
            use sharecraft::lan_directory::{Policy,Directory};
            let policy:Policy=serde_json::from_slice(&data)?;
            let address=policy.listen;
            directory=Some(Arc::new(Directory::new(policy)?));
            (address,BTreeSet::new())
        }
        #[cfg(not(feature="signaling-tls"))]
        return Err(invalid());
    }else{
        (args[2].parse::<SocketAddr>().map_err(|_|invalid())?,serde_json::from_slice::<BTreeSet<String>>(&data).map_err(|_|invalid())?)
    };
    let relay=Arc::new(Mutex::new(Relay::new(allowed)?));
    #[cfg(feature="signaling-tls")]
    let tls_config=if tls{
        use rustls::pki_types::{CertificateDer,PrivatePkcs8KeyDer};
        fn bounded(path:&str)->io::Result<Vec<u8>>{
            let mut data=Vec::new();fs::File::open(path)?.take(65537).read_to_end(&mut data)?;
            if data.is_empty()||data.len()>65536{return Err(invalid());}Ok(data)
        }
        let cert=if lan{3}else{4};
        let mut chain=vec![CertificateDer::from(bounded(&args[cert])?)];
        for path in &args[cert+2..]{
            let cert=bounded(path)?;
            eprintln!("Presented chain certificate SHA-256: {}",sharecraft::signaling_tls::ca_fingerprint(&cert));
            chain.push(CertificateDer::from(cert));
        }
        Some(sharecraft::signaling_tls::server_config(chain,PrivatePkcs8KeyDer::from(bounded(&args[cert+1])?).into())?)
    }else{None};
    let listener=if network{bind_network(address)?}else{bind_loopback(address)?};
    let active=Arc::new(Mutex::new(Admission::default()));
    eprintln!("Experimental signaling listening on {} (TLS: {}, private network: {}). Do not expose to the public Internet.",listener.local_addr()?,tls,network);
    let mut attempts=AttemptBudget::new(Instant::now());
    // At 256 peers every five seconds a pinned CA probe can double the connection rate.
    if lan{attempts.rate=128;attempts.tokens=256;}
    for incoming in listener.incoming(){
        let stream=match incoming{
            Ok(stream)=>stream,
            Err(e) if matches!(e.kind(),io::ErrorKind::Interrupted|io::ErrorKind::ConnectionAborted|io::ErrorKind::ConnectionReset)=>continue,
            Err(e)=>return Err(e),
        };

        let Ok(peer)=stream.peer_addr()else{continue;};
        #[cfg(feature="signaling-tls")]
        let lan_peer=if let Some(dir)=&directory{
            let IpAddr::V4(ip)=peer.ip() else{continue;};
            if !dir.permits(ip){continue;}
            Some((dir.clone(),ip))
        }else{None};
        if !attempts.allow(Instant::now()){continue;}
        let Some(slot)=Slot::acquire(&active,peer.ip())else{continue;};
        let shared=relay.clone();
        #[cfg(feature="signaling-tls")]
        let config=tls_config.clone();
        if thread::Builder::new().name("signaling-connection".into()).spawn(move||{
            let _slot=slot;
            #[cfg(feature="signaling-tls")]
            if let Some(config)=config{
                if let Ok(wire)=sharecraft::signaling_tls::accept(stream,config){
                    if let Some((dir,ip))=lan_peer{let _=dir.serve(wire,ip);}
                    else{let _=serve_mode(wire,shared,!network);}
                }
                return;
            }
            let _=stream.set_nodelay(true);let _=serve(stream,shared);
        }).is_err(){eprintln!("Signaling connection worker unavailable.");}
    }
    Ok(())
}
fn main(){if let Err(e)=run(){eprintln!("ShareCraft signaling: {e}");std::process::exit(1);}}
#[cfg(test)]
mod tests{
    use super::*;
    use sharecraft::{identity,public_id,signaling::{Kind,relay::InvitationStatus},signaling_client::Client,signaling_wire::{FRAME_LIMIT,REQUEST_TIME}};
    use std::io::Write;
    #[test]fn authenticated_opt_in_presence(){
        let a=identity();let b=identity();let unknown=public_id(&identity());
        let aid=public_id(&a);let bid=public_id(&b);
        let shared=Arc::new(Mutex::new(Relay::new([aid.clone(),bid.clone()].into_iter().collect()).unwrap()));
        let listener=bind_loopback("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr=listener.local_addr().unwrap();
        let server=thread::spawn(move||{
            let mut workers=Vec::new();
            for _ in 0..2{let (socket,_)=listener.accept().unwrap();let relay=shared.clone();workers.push(thread::spawn(move||{let _=serve(socket,relay);}));}
            for worker in workers{worker.join().unwrap();}
        });
        let mut x=Client::connect_local(addr,&a).unwrap();
        let mut y=Client::connect_local(addr,&b).unwrap();
        let query=vec![bid.clone(),unknown.clone()];
        assert!(x.presence(&query).unwrap().is_empty());
        y.set_presence_viewers(&[unknown.clone()]).unwrap();
        assert!(x.presence(&query).unwrap().is_empty());
        y.set_presence_viewers(&[aid.clone()]).unwrap();
        assert_eq!(x.presence(&query).unwrap(),vec![bid.clone()]);
        assert!(y.presence(&[aid.clone()]).unwrap().is_empty());
        assert!(y.set_presence_viewers(&[bid.clone()]).is_err());
        assert!(y.set_presence_viewers(&[aid.clone(),aid.clone()]).is_err());
        assert_eq!(x.presence(&query).unwrap(),vec![bid.clone()]);
        assert!(x.presence(&[aid.clone()]).is_err());
        assert!(x.presence(&[bid.clone(),bid]).is_err());
        y.set_presence_viewers(&[]).unwrap();
        assert!(x.presence(&query).unwrap().is_empty());
        y.set_presence_viewers(&[aid.clone()]).unwrap();
        assert_eq!(x.presence(&query).unwrap(),vec![query[0].clone()]);
        y.set_presence(false).unwrap();
        assert!(x.presence(&query).unwrap().is_empty());
        drop(x);drop(y);server.join().unwrap();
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
        let mut x=Client::connect_local(addr,&a).unwrap();let mut y=Client::connect_local(addr,&b).unwrap();
        let invitation=x.invite(&public_id(&b)).unwrap();
        let id=invitation.session.clone();
        assert_eq!(y.invitations().unwrap(),vec![invitation.clone()]);
        assert_eq!(x.status(&id).unwrap(),InvitationStatus::Pending);
        y.decide(&invitation,true).unwrap();
        assert_eq!(x.status(&id).unwrap(),InvitationStatus::Accepted);
        x.start_accepted(&id).unwrap();
        x.send(&id,&a,Kind::Offer,"test offer".into()).unwrap();
        let signal=y.receive().unwrap().unwrap();
        assert_eq!(signal.payload,"test offer");
        y.send(&id,&b,Kind::Answer,"test answer".into()).unwrap();
        assert_eq!(x.receive().unwrap().unwrap().payload,"test answer");
        x.ping().unwrap();
        drop(x);drop(y);server.join().unwrap();
    }
    #[cfg(feature="signaling-tls-tests")]
    #[test]fn tls_authenticated_route_and_certificate_rejection(){
        use sharecraft::signaling_tls::{client_config,server_config,accept};
        use rustls::pki_types::{PrivatePkcs8KeyDer,ServerName};
        use rcgen::{Certificate,CertificateParams,KeyPair,IsCa,BasicConstraints,KeyUsagePurpose,ExtendedKeyUsagePurpose,DnType};
        // In-memory, ephemeral test keys avoid platform OpenSSL/LibreSSL
        // extension encoders, shell path conversion, and fixture files.
        fn ca(name:&str)->(Certificate,KeyPair){
            let key=KeyPair::generate().unwrap();
            let mut params=CertificateParams::new(Vec::<String>::new()).unwrap();
            params.distinguished_name.push(DnType::CommonName,name);
            params.is_ca=IsCa::Ca(BasicConstraints::Constrained(0));
            params.key_usages=vec![KeyUsagePurpose::KeyCertSign,KeyUsagePurpose::CrlSign];
            (params.self_signed(&key).unwrap(),key)
        }
        let (root,root_key)=ca("ShareCraft test root");
        let (other,_)=ca("Unrelated test root");
        let leaf_key=KeyPair::generate().unwrap();
        let mut leaf=CertificateParams::new(vec!["localhost".to_string()]).unwrap();
        leaf.distinguished_name.push(DnType::CommonName,"localhost");
        leaf.key_usages=vec![KeyUsagePurpose::DigitalSignature];
        leaf.extended_key_usages=vec![ExtendedKeyUsagePurpose::ServerAuth];
        let cert=leaf.signed_by(&leaf_key,&root,&root_key).unwrap();
        let trusted=client_config(vec![root.der().clone()]).unwrap();
        let unrelated=client_config(vec![other.der().clone()]).unwrap();
        let config=server_config(vec![cert.der().clone()],PrivatePkcs8KeyDer::from(leaf_key.serialize_der()).into()).unwrap();
        let a=identity();let b=identity();
        let shared=Arc::new(Mutex::new(Relay::new([public_id(&a),public_id(&b)].into_iter().collect()).unwrap()));
        let listener=bind_loopback("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr=listener.local_addr().unwrap();
        let server=thread::spawn(move||{
            let mut workers=Vec::new();
            for _ in 0..4{
                let (socket,_)=listener.accept().unwrap();let c=config.clone();let r=shared.clone();
                workers.push(thread::spawn(move||{if let Ok(wire)=accept(socket,c){let _=serve(wire,r);}}));
            }
            for w in workers{w.join().unwrap();}
        });
        let name=||ServerName::try_from("localhost").unwrap();
        assert!(Client::connect_tls(addr,name(),unrelated,&a).is_err());
        assert!(Client::connect_tls(addr,ServerName::try_from("wrong.example").unwrap(),trusted.clone(),&a).is_err());
        let mut x=Client::connect_tls(addr,name(),trusted.clone(),&a).unwrap();
        let mut y=Client::connect_tls(addr,name(),trusted,&b).unwrap();
        let invitation=x.invite(&public_id(&b)).unwrap();let id=invitation.session.clone();
        assert_eq!(y.invitations().unwrap(),vec![invitation.clone()]);
        y.decide(&invitation,true).unwrap();x.start_accepted(&id).unwrap();
        x.send(&id,&a,Kind::Offer,"encrypted offer".into()).unwrap();
        assert_eq!(y.receive().unwrap().unwrap().payload,"encrypted offer");
        y.send(&id,&b,Kind::Answer,"encrypted answer".into()).unwrap();
        assert_eq!(x.receive().unwrap().unwrap().payload,"encrypted answer");
        drop(x);drop(y);server.join().unwrap();
    }
    #[cfg(feature="webrtc-engine")]
    #[test]fn signaling_to_webrtc_encrypted_session(){
        use sharecraft::remote_session::{self,Cancellation};
        let a=identity();let b=identity();let aid=public_id(&a);let bid=public_id(&b);
        let shared=Arc::new(Mutex::new(Relay::new([aid,bid.clone()].into_iter().collect()).unwrap()));
        let listener=bind_loopback("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr=listener.local_addr().unwrap();
        let relay=thread::spawn(move||{
            let mut workers=Vec::new();
            for _ in 0..2{
                let (socket,_)=listener.accept().unwrap();let r=shared.clone();
                workers.push(thread::spawn(move||{let _=serve(socket,r);}));
            }
            for worker in workers{worker.join().unwrap();}
        });
        let mut sender=Client::connect_local(addr,&a).unwrap();
        let mut receiver=Client::connect_local(addr,&b).unwrap();
        let responder=thread::spawn(move||{
            let until=Instant::now()+Duration::from_secs(60);
            let invitation=loop{
                assert!(Instant::now()<until);
                if let Some(i)=receiver.invitations().unwrap().into_iter().next(){break i;}
                thread::sleep(Duration::from_millis(200));
            };
            let mut remote=remote_session::accept(&mut receiver,&b,&invitation,vec![],&Cancellation::default()).unwrap();
            let s=remote.session();
            assert_eq!(s.receive().unwrap(),vec![9;65536]);
            s.send(b"remote reply").unwrap();
            assert_eq!(s.receive().unwrap(),b"done");
            s.code.clone()
        });
        let mut remote=remote_session::initiate(&mut sender,&a,&bid,vec![],&Cancellation::default()).unwrap();
        let s=remote.session();
        s.send(&vec![9;65536]).unwrap();
        assert_eq!(s.receive().unwrap(),b"remote reply");
        s.send(b"done").unwrap();
        let code=s.code.clone();
        assert_eq!(code,responder.join().unwrap());
        drop(remote);drop(sender);relay.join().unwrap();
    }
    #[cfg(feature="webrtc-engine")]
    #[test]
    fn managed_webrtc_invitation_declined() {
        use sharecraft::manager::{Manager, Phase};
        let (a, b) = (identity(), identity());
        let bid = public_id(&b);
        let allowed = [public_id(&a), bid.clone()].into_iter().collect();
        let relay = Arc::new(Mutex::new(Relay::new(allowed).unwrap()));
        let listener = bind_loopback("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let mut workers = Vec::new();
            for _ in 0..2 {
                let (socket, _) = listener.accept().unwrap();
                let shared = relay.clone();
                workers.push(thread::spawn(move || { let _ = serve(socket, shared); }));
            }
            for worker in workers { worker.join().unwrap(); }
        });
        let sender = Client::connect_local(addr, &a).unwrap();
        let mut receiver = Client::connect_local(addr, &b).unwrap();
        let manager = Manager::new(a, "sender".into()).unwrap();
        let id = manager.send_remote_text(sender, bid, "test".into(), vec![]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        let invitation = loop {
            assert!(Instant::now() < deadline, "invitation missing");
            if let Some(i) = receiver.invitations().unwrap().pop() { break i; }
            thread::sleep(Duration::from_millis(50));
        };
        receiver.decide(&invitation, false).unwrap();
        loop {
            let job = manager.snapshots().into_iter().find(|job| job.id == id).unwrap();
            if job.phase.terminal() {
                assert_eq!(job.phase, Phase::Declined);
                assert_eq!(job.result.as_deref(), Some("Approval declined"));
                break;
            }
            assert!(Instant::now() < deadline, "sender did not observe decline");
            thread::sleep(Duration::from_millis(50));
        }
        drop(receiver);
        server.join().unwrap();
    }
    #[cfg(feature="webrtc-engine")]
    #[test]fn managed_webrtc_file_approval(){managed_webrtc_approval(false,false);}
    #[cfg(feature="webrtc-engine")]
    #[test]fn managed_webrtc_text_approval(){managed_webrtc_approval(true,false);}
    #[cfg(feature="webrtc-engine")]
    #[test]
    #[ignore="requires isolated authenticated coturn fixture"]
    fn managed_turn_file_approval(){managed_webrtc_approval(false,true);}
    #[cfg(feature="webrtc-engine")]
    #[test]
    #[ignore="requires isolated authenticated coturn fixture"]
    fn managed_turn_text_approval(){managed_webrtc_approval(true,true);}
    #[cfg(feature="webrtc-engine")]
    fn managed_webrtc_approval(text:bool,relay_only:bool){
        use sharecraft::manager::{Manager,Phase,Snapshot};
        fn wait(m:&Manager,id:u64,phase:Phase)->Snapshot{
            let until=Instant::now()+Duration::from_secs(120);
            loop{
                let s=m.snapshots().into_iter().find(|s|s.id==id).unwrap();
                if s.phase==phase{return s;}
                assert!(!s.phase.terminal()&&Instant::now()<until,"job {id}: expected {:?}, got {:?}, result {:?}",phase,s.phase,s.result);
                thread::sleep(Duration::from_millis(20));
            }
        }
        let a=identity();let b=identity();let bid=public_id(&b);
        let shared=Arc::new(Mutex::new(Relay::new([public_id(&a),bid.clone()].into_iter().collect()).unwrap()));
        let listener=bind_loopback("127.0.0.1:0".parse().unwrap()).unwrap();let addr=listener.local_addr().unwrap();
        let relay=thread::spawn(move||{
            let mut workers=Vec::new();
            for _ in 0..2{let (socket,_)=listener.accept().unwrap();let r=shared.clone();workers.push(thread::spawn(move||{let _=serve(socket,r);}));}
            for w in workers{w.join().unwrap();}
        });
        let sender=Client::connect_local(addr,&a).unwrap();let mut receiver=Client::connect_local(addr,&b).unwrap();
        let am=Manager::new(a,"a".into()).unwrap().with_relay_only(relay_only);let bm=Manager::new(b,"b".into()).unwrap().with_relay_only(relay_only);
        let servers=if relay_only{
            let mut c=sharecraft::remote_config::RemoteConfig::default();
            c.enabled=true;c.endpoint=Some(addr);c.server_name="localhost".into();
            c.ice_servers_with_turn(&std::env::var("SHARECRAFT_TURN_URL").expect("fixture URL"),&std::env::var("SHARECRAFT_TURN_USERNAME").expect("fixture username"),&std::env::var("SHARECRAFT_TURN_PASSWORD").expect("fixture password")).unwrap()
        }else{vec![]};
        let source=tempfile::tempdir().unwrap();let root=tempfile::tempdir().unwrap();
        let file=source.path().join("remote.txt");let content=vec![17u8;65536];fs::write(&file,&content).unwrap();
        let message="Independent remote text: café\nLine two";
        let aj=if text{
            am.send_remote_text(sender,bid,message.into(),servers.clone()).unwrap()
        }else{am.send_remote_files(sender,bid,vec![file],servers.clone()).unwrap()};
        let until=Instant::now()+Duration::from_secs(30);
        let invitation=loop{
            assert!(Instant::now()<until);
            if let Some(i)=receiver.invitations().unwrap().into_iter().next(){break i;}
            thread::sleep(Duration::from_millis(200));
        };
        let bj=bm.receive_remote(receiver,invitation,root.path().to_owned(),servers).unwrap();
        let ac=wait(&am,aj,Phase::Verify).verification_code.unwrap();let bc=wait(&bm,bj,Phase::Verify).verification_code.unwrap();
        assert_eq!(ac,bc);assert!(bm.approve(bj,true).is_err());
        am.verify(aj,&ac).unwrap();bm.verify(bj,&bc).unwrap();
        wait(&bm,bj,Phase::AwaitingApproval);
        let prompt=bm.approval_prompt(bj).unwrap();
        if text{assert!(prompt.files.is_none());}
        else{assert_eq!(prompt.files.unwrap()[0].filename,"remote.txt");}
        assert!(fs::read_dir(root.path()).unwrap().next().is_none());
        bm.approve(bj,true).unwrap();
        let sent=wait(&am,aj,Phase::Completed);
        let received=wait(&bm,bj,Phase::Completed);
        if text{
            assert_eq!(sent.result.as_deref(),Some("Text acknowledged"));
            let result=received.result.unwrap();
            let encoded=result.strip_prefix("Received text: ").unwrap();
            assert_eq!(serde_json::from_str::<String>(encoded).unwrap(),message);
            assert!(fs::read_dir(root.path()).unwrap().next().is_none());
        }else{
            assert_eq!(sent.result.as_deref(),Some("Remote publication acknowledged"));
            assert_eq!(fs::read(bm.received_directory(bj).unwrap().join("remote.txt")).unwrap(),content);
        }
        relay.join().unwrap();
    }
    #[cfg(feature="signaling-tls-tests")]
    #[test]fn automatic_private_ca_discovery_and_authentication(){
        use rcgen::{CertificateParams,KeyPair,IsCa,BasicConstraints};
        use rustls::pki_types::PrivatePkcs8KeyDer;
        use sharecraft::{remote_config::RemoteConfig,signaling_tls::{server_config,accept,ca_fingerprint}};
        let root_key=KeyPair::generate().unwrap();
        let mut root_params=CertificateParams::new(Vec::<String>::new()).unwrap();
        root_params.is_ca=IsCa::Ca(BasicConstraints::Unconstrained);
        let root=root_params.self_signed(&root_key).unwrap();
        let leaf_key=KeyPair::generate().unwrap();
        let leaf=CertificateParams::new(vec!["localhost".to_string()]).unwrap().signed_by(&leaf_key,&root,&root_key).unwrap();
        let config=server_config(vec![leaf.der().clone(),root.der().clone()],PrivatePkcs8KeyDer::from(leaf_key.serialize_der()).into()).unwrap();
        let key=identity();
        let shared=Arc::new(Mutex::new(Relay::new([public_id(&key)].into_iter().collect()).unwrap()));
        let listener=bind_loopback("127.0.0.1:0".parse().unwrap()).unwrap();let addr=listener.local_addr().unwrap();
        let worker=thread::spawn(move||{
            for _ in 0..5{
                let (socket,_)=listener.accept().unwrap();
                if let Ok(wire)=accept(socket,config.clone()){let _=serve(wire,shared.clone());}
            }
        });
        let mut c=RemoteConfig{enabled:true,endpoint:Some(addr),server_name:"localhost".into(),ca_fingerprint:"0".repeat(64),..Default::default()};
        assert!(c.connect(&key).is_err());
        c.ca_fingerprint=ca_fingerprint(root.der().as_ref());c.server_name="wrong.example".into();
        assert!(c.connect(&key).is_err());
        c.server_name="localhost".into();
        let mut client=c.connect(&key).unwrap();client.ping().unwrap();drop(client);
        worker.join().unwrap();
    }
    #[test]fn connection_attempt_budget_is_bounded(){
        let now=Instant::now();let mut b=AttemptBudget::new(now);
        for _ in 0..32{assert!(b.allow(now));}
        assert!(!b.allow(now));
        for _ in 0..16{assert!(b.allow(now+Duration::from_secs(1)));}
        assert!(!b.allow(now+Duration::from_secs(1)));
        assert!(b.allow(now+Duration::from_secs(100)));
    }
    #[test]fn private_dispatch_rejects_manual_grants(){
        let a=identity();let b=identity();
        let mut relay=Relay::new([public_id(&a),public_id(&b)].into_iter().collect()).unwrap();
        let na=relay.challenge(&public_id(&a)).unwrap();
        let nb=relay.challenge(&public_id(&b)).unwrap();
        let _ha=relay.authenticate(&na,&sharecraft::signaling::relay::prove(&a,&na).unwrap()).unwrap();
        let hb=relay.authenticate(&nb,&sharecraft::signaling::relay::prove(&b,&nb).unwrap()).unwrap();
        let login=Login{relay:Arc::new(Mutex::new(relay)),handle:hb};
        let id="AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".to_string();
        assert!(dispatch(&login,Request::Grant{initiator:public_id(&a),session:id},false).is_err());
    }
    #[test]fn admission_limits_and_releases_slots(){
        let state=Arc::new(Mutex::new(Admission::default()));
        let ip:IpAddr="192.168.1.2".parse().unwrap();
        let slots:Vec<_>=(0..MAX_PER_IP).map(|_|Slot::acquire(&state,ip).unwrap()).collect();
        assert!(Slot::acquire(&state,ip).is_none());
        assert!(Slot::acquire(&state,"::ffff:192.168.1.2".parse().unwrap()).is_none());
        let mut other=Vec::new();
        for host in 3..10{
            let addr:IpAddr=format!("192.168.1.{host}").parse().unwrap();
            for _ in 0..MAX_PER_IP{other.push(Slot::acquire(&state,addr).unwrap());}
        }
        assert!(Slot::acquire(&state,"192.168.1.100".parse().unwrap()).is_none());
        drop(other);drop(slots);
        assert_eq!(state.lock().unwrap().active,0);
        assert!(state.lock().unwrap().by_ip.is_empty());
        assert!(Slot::acquire(&state,ip).is_some());
    }
    #[test]fn private_mode_rejects_unsafe_addresses(){
        for addr in ["0.0.0.0:52639","[::]:52639","8.8.8.8:52639","127.0.0.1:52639","192.168.1.1:0"]{
            assert!(bind_network(addr.parse().unwrap()).is_err());
        }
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
