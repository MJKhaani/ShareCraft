//! IPv4 LAN discovery. Advertised identities are unverified until handshake.
use crate::{Discovery, DeviceInfo, GROUP, PORT, platform, public_id};
use k256::ecdsa::SigningKey;
use socket2::{Domain, Protocol, Socket, Type};
use std::{collections::{HashMap, HashSet}, io, net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket}, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}, thread, time::{Duration, Instant}};

const MAX_PACKET: usize = 8192;
const MAX_PEERS: usize = 256;
const EXPIRY: Duration = Duration::from_secs(20);
fn group() -> Ipv4Addr { GROUP.parse().expect("constant multicast address") }
fn interfaces() -> io::Result<Vec<(Ipv4Addr, Ipv4Addr)>> {
    let selected: Option<Ipv4Addr> = std::env::var("SHARECRAFT_INTERFACE").ok()
        .map(|s| s.parse().map_err(|_| io::Error::other("SHARECRAFT_INTERFACE must be an IPv4 address"))).transpose()?;
    let mut seen = HashSet::new();
    let result: Vec<_> = if_addrs::get_if_addrs()?.into_iter().filter_map(|i| {
        match i.addr {
            if_addrs::IfAddr::V4(a) if !a.ip.is_unspecified() && !a.ip.is_loopback() &&
                selected.is_none_or(|s| s == a.ip) && seen.insert(a.ip) =>
                Some((a.ip, a.broadcast.unwrap_or(Ipv4Addr::BROADCAST))),
            _ => None,
        }
    }).collect();
    if result.is_empty() { return Err(io::Error::other("no eligible IPv4 LAN interface")); }
    Ok(result)
}
#[derive(Debug)]
pub struct Peer { pub packet: Discovery, pub address: SocketAddr, seen: Instant }
#[derive(Default)]
pub struct PeerCache { peers: HashMap<String, Peer> }
impl PeerCache {
    pub fn observe(&mut self, packet: Discovery, from: SocketAddr, self_id: &str, now: Instant) {
        self.expire(now);
        if packet.public_key == self_id { return; }
        if !packet.discoverable { self.peers.remove(&packet.public_key); return; }
        if !packet.valid_peer() { return; }
        if self.peers.len() >= MAX_PEERS && !self.peers.contains_key(&packet.public_key) { return; }
        let address = SocketAddr::new(from.ip(), packet.port);
        self.peers.insert(packet.public_key.clone(), Peer { packet, address, seen: now });
    }
    pub fn expire(&mut self, now: Instant) { self.peers.retain(|_,p| now.saturating_duration_since(p.seen) < EXPIRY); }
    pub fn into_peers(self) -> Vec<Peer> {
        let mut out: Vec<_> = self.peers.into_values().collect();
        out.sort_by(|a,b| a.packet.public_key.cmp(&b.packet.public_key)); out
    }
}
pub(crate) fn packet(key: &SigningKey, name: &str, port: u16, visible: bool) -> Discovery {
    let mut p = Discovery::probe(key);
    p.request = false;
    if visible {
        p.discoverable = true; p.port = port;
        p.device_info = DeviceInfo { name: name.into(), kind: platform().into(), sharecraft_avatar_v1:None, os: crate::advertised_os::hint().map(str::to_owned) };
    }
    p
}
pub fn scan(key: &SigningKey, duration: Duration) -> io::Result<Vec<Peer>> {
    scan_desktop(key,duration,None)
}

// If the fixed UDP port is reserved, let the same outbound probe that
// reaches another desktop carry our visible TCP endpoint. Recheck consent
// on every transmission so pausing or hiding revokes in-flight scans.
pub struct ScanAdvertisement {
    reply:Arc<Mutex<Vec<u8>>>,
    stop:Arc<AtomicBool>,
}
impl ScanAdvertisement{
    fn probe(&self,id:&str)->Option<Vec<u8>>{
        let mut p:Discovery=serde_json::from_slice(&self.reply.lock().ok()?).ok()?;
        if self.stop.load(Ordering::Acquire)||p.public_key!=id||!p.discoverable{return None;}
        p.request=true;
        serde_json::to_vec(&p).ok()
    }
}
pub fn scan_desktop(key:&SigningKey,duration:Duration,advertisement:Option<ScanAdvertisement>)->io::Result<Vec<Peer>>{
    let mut sockets = Vec::new();
    for (ip,broadcast) in interfaces()? {
        let attempt = (|| -> io::Result<UdpSocket> {
            let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
            socket.bind(&SocketAddrV4::new(ip,0).into())?;
            socket.set_multicast_if_v4(&ip)?;
            // OpenBSD expects a u_char here, but socket2 0.5 passes a c_int.
            // Keep the kernel's one-hop multicast default there for LAN discovery.
            #[cfg(not(target_os="openbsd"))]
            socket.set_multicast_ttl_v4(32)?;
            socket.set_broadcast(true)?;
            socket.set_nonblocking(true)?;
            Ok(socket.into())
        })();
        match attempt { Ok(s) => sockets.push((s,broadcast)), Err(e) => eprintln!("Discovery interface unavailable: {}",e.kind()) }
    }
    if sockets.is_empty() { return Err(io::Error::other("no usable discovery socket")); }
    let id = public_id(key);
    let payload = serde_json::to_vec(&Discovery::probe(key)).map_err(io::Error::other)?;
    let mut cache = PeerCache::default();
    let start = Instant::now();
    let mut next = start;
    let mut buf = [0; MAX_PACKET + 1];
    while start.elapsed() < duration {
        let now = Instant::now();
        if now >= next {
            let visible=advertisement.as_ref().and_then(|a|a.probe(&id));
            let payload=visible.as_deref().unwrap_or(&payload);
            let mut sent = false;
            for (s,b) in &sockets {
                sent |= s.send_to(payload,(group(),PORT)).is_ok();
                sent |= s.send_to(payload,(*b,PORT)).is_ok();
            }
            if !sent { return Err(io::Error::other("all discovery probe sends failed")); }
            next = now + Duration::from_secs(2);
        }
        for (s,_) in &sockets {
            for _ in 0..64 {
                match s.recv_from(&mut buf) {
                    Ok((n,from)) if n <= MAX_PACKET => {
                        if let Ok(p) = serde_json::from_slice::<Discovery>(&buf[..n]) { cache.observe(p,from,&id,now); }
                    }
                    Ok(_) => {},
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
        }
        cache.expire(now);
        thread::sleep(Duration::from_millis(25));
    }
    Ok(cache.into_peers())
}
// Keep the socket alive across VPN, DHCP and Wi-Fi changes. Never block
// the UI while enumerating interfaces or retrying a failed membership.
fn reconcile_memberships(joined:&mut HashSet<Ipv4Addr>,available:HashSet<Ipv4Addr>,
    mut update:impl FnMut(Ipv4Addr,bool)->bool){
    joined.retain(|ip|available.contains(ip)||!update(*ip,false));
    for ip in available{
        if !joined.contains(&ip)&&update(ip,true){joined.insert(ip);}
    }
}
// A visible desktop also advertises from each local address. An outbound
// announcement works when a firewall filters unsolicited inbound probes.
// Never repeat or forward another peer's packet.
fn announce(ip:Ipv4Addr,broadcast:Ipv4Addr,bytes:&[u8])->io::Result<()>{
    send_announcement(ip,group(),broadcast,PORT,bytes)
}
fn send_announcement(ip:Ipv4Addr,multicast:Ipv4Addr,broadcast:Ipv4Addr,port:u16,bytes:&[u8])->io::Result<()>{
    let socket=Socket::new(Domain::IPV4,Type::DGRAM,Some(Protocol::UDP))?;
    socket.bind(&SocketAddrV4::new(ip,0).into())?;
    // A loopback unicast destination needs no multicast-capable interface.
    if multicast.is_multicast() {
        socket.set_multicast_if_v4(&ip)?;
        // OpenBSD's default is already one hop (see scan_desktop).
        #[cfg(not(target_os="openbsd"))]
        socket.set_multicast_ttl_v4(1)?;
    }
    socket.set_broadcast(true)?;
    let sender:UdpSocket=socket.into();
    let first=sender.send_to(bytes,(multicast,port));
    sender.send_to(bytes,(broadcast,port)).or(first).map(|_|())
}

// Report whether a unicast response is needed. Never answer an announcement.
fn observe_datagram(mut p:Discovery,from:SocketAddr,id:&str,cache:Option<&Mutex<PeerCache>>)->bool{
    if p.public_key==id{return false;}
    let request=p.request;
    if p.discoverable{
        if !p.valid_peer(){return false;}
        if let Some(cache)=cache{
            cache.lock().unwrap().observe(p,from,id,Instant::now());
        }
        return request;
    }
    // A hidden probe has port zero and must never add a peer.
    p.discoverable=true;
    p.port=1;
    request&&p.valid_peer()
}
pub struct Responder { pub outbound_only:bool, pub bind_error:Option<io::Error>, observed:Arc<Mutex<PeerCache>>, online:Arc<AtomicBool>, reply:Arc<Mutex<Vec<u8>>>, stop: Arc<AtomicBool>, worker: Option<thread::JoinHandle<()>> }
impl Responder {
    pub fn scan_advertisement(&self)->Option<ScanAdvertisement>{
        self.outbound_only.then(||ScanAdvertisement{reply:self.reply.clone(),stop:self.stop.clone()})
    }
    pub fn take_observed(&self)->Vec<Peer>{
        let Ok(mut cache)=self.observed.try_lock()else{return Vec::new()};
        cache.expire(Instant::now());
        std::mem::take(&mut *cache).into_peers()
    }
    pub fn online(&self)->bool{self.online.load(Ordering::Acquire)&&!self.stopped()}
    pub fn stopped(&self)->bool{self.worker.as_ref().is_none_or(|w|w.is_finished())}
    pub fn set_avatar(&self,checksum:Option<&str>)->io::Result<()>{
        let mut reply=self.reply.lock().unwrap();
        let mut info:Discovery=serde_json::from_slice(&reply)?;
        info.device_info.sharecraft_avatar_v1=checksum.map(str::to_owned);
        *reply=serde_json::to_vec(&info)?;
        Ok(())
    }
    pub fn update_advertisement(&self,name:&str,port:u16)->io::Result<()>{
        if port==0||name.trim().is_empty()||name.len()>256||name.chars().any(char::is_control){return Err(io::Error::other("invalid discovery name"));}
        let mut reply=self.reply.lock().unwrap();
        let mut info:Discovery=serde_json::from_slice(&reply)?;
        info.device_info.name=name.into();info.port=port;
        *reply=serde_json::to_vec(&info)?;
        Ok(())
    }
    pub fn shutdown_async(mut self){
        self.stop.store(true,Ordering::Release);
        drop(self.worker.take());
    }
}
impl Drop for Responder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(w) = self.worker.take() { let _ = w.join(); }
    }
}
pub fn start_responder(key: &SigningKey, name: &str, port: u16) -> io::Result<Responder> {
    start_listener(key,name,port,false)
}
pub fn start_desktop_responder(key:&SigningKey,name:&str,port:u16)->io::Result<Responder>{
    start_listener(key,name,port,true)
}
// A reserved or exclusively bound UDP port must not disable outbound
// advertisements. Never substitute an ephemeral port for the TCP endpoint.
fn listener_socket(advertise:bool, bind:impl FnOnce()->io::Result<UdpSocket>)->io::Result<(Option<UdpSocket>,Option<io::Error>)>{
    match bind(){
        Ok(socket)=>Ok((Some(socket),None)),
        Err(e) if advertise && matches!(e.kind(),io::ErrorKind::PermissionDenied|io::ErrorKind::AddrInUse)=>Ok((None,Some(e))),
        Err(e)=>Err(e),
    }
}
fn start_listener(key:&SigningKey,name:&str,port:u16,advertise:bool)->io::Result<Responder>{
    if name.is_empty() || name.len() > 256 || name.chars().any(char::is_control) || port == 0 {
        return Err(io::Error::other("invalid discovery name or port"));
    }
    let (listener,bind_error)=listener_socket(advertise,||{
        let socket=Socket::new(Domain::IPV4,Type::DGRAM,Some(Protocol::UDP))?;
        socket.set_reuse_address(true)?;
        socket.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED,PORT).into())?;
        Ok(socket.into())
    })?;
    let outbound_only=listener.is_none();
    if let Ok(selected)=std::env::var("SHARECRAFT_INTERFACE"){
        selected.parse::<Ipv4Addr>().map_err(|_|io::Error::other("SHARECRAFT_INTERFACE must be an IPv4 address"))?;
    }
    if let Some(sock)=&listener{sock.set_read_timeout(Some(Duration::from_millis(200)))?;}
    let reply = serde_json::to_vec(&packet(key,name,port,true)).map_err(io::Error::other)?;
    let reply=Arc::new(Mutex::new(reply));
    let observed=Arc::new(Mutex::new(PeerCache::default()));
    let incoming=observed.clone();
    let current=reply.clone();
    let id = public_id(key);
    let stop = Arc::new(AtomicBool::new(false));
    let online=Arc::new(AtomicBool::new(false));
    let ready=online.clone();
    let flag = stop.clone();
    let worker = thread::spawn(move || {
        let mut buf = [0; MAX_PACKET + 1];
        let mut window = Instant::now();
        let mut count = 0;
        let Some(sock)=listener else{
            // Runtime reaps the worker and retries the normal listener.
            for _ in 0..6{
                let bytes=current.lock().unwrap().clone();
                let mut sent=false;
                for (ip,broadcast) in interfaces().unwrap_or_default(){
                    if flag.load(Ordering::Acquire){return;}
                    sent |= announce(ip,broadcast,&bytes).is_ok();
                }
                ready.store(sent,Ordering::Release);
                for _ in 0..25{
                    if flag.load(Ordering::Acquire){return;}
                    thread::sleep(Duration::from_millis(200));
                }
            }
            return;
        };
        let mut joined=HashSet::new();
        let mut refresh=Instant::now();
        while !flag.load(Ordering::Relaxed) {
            if Instant::now()>=refresh{
                let networks=interfaces().unwrap_or_default();
                let available:HashSet<_>=networks.iter().map(|&(ip,_)|ip).collect();
                ready.store(!available.is_empty(),Ordering::Release);
                reconcile_memberships(&mut joined,available,|ip,join|{
                    if join{sock.join_multicast_v4(&group(),&ip).is_ok()}
                    else{let _=sock.leave_multicast_v4(&group(),&ip);true}
                });
                if advertise{
                    let bytes=current.lock().unwrap().clone();
                    for (ip,broadcast) in networks{
                        if flag.load(Ordering::Acquire){return;}
                        let _=announce(ip,broadcast,&bytes);
                    }
                }
                refresh=Instant::now()+Duration::from_secs(5);
            }
            match sock.recv_from(&mut buf) {
                Ok((n,from)) if n <= MAX_PACKET => {
                    if window.elapsed() >= Duration::from_secs(1) { window = Instant::now(); count = 0; }
                    if count >= 20 { continue; }
                    if !ready.load(Ordering::Acquire)||flag.load(Ordering::Acquire){continue;}
                    if let Ok(p)=serde_json::from_slice::<Discovery>(&buf[..n]){
                        if p.public_key==id{continue;}
                        count+=1;
                        if observe_datagram(p,from,&id,advertise.then_some(incoming.as_ref()))&&!flag.load(Ordering::Acquire){
                            let bytes=current.lock().unwrap().clone();
                            let _=sock.send_to(&bytes,from);
                        }
                    }
                }
                Ok(_) => {},
                Err(e) if matches!(e.kind(),io::ErrorKind::WouldBlock|io::ErrorKind::TimedOut|io::ErrorKind::Interrupted|io::ErrorKind::ConnectionReset|io::ErrorKind::ConnectionRefused) => {},
                Err(_) => { eprintln!("Discovery responder stopped after socket error"); break; }
            }
        }
    });
    Ok(Responder { outbound_only,bind_error, observed,online,reply, stop, worker: Some(worker) })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fallback_probe_is_visible_until_paused(){
        let key=crate::identity();
        let probe=ScanAdvertisement{
            reply:Arc::new(Mutex::new(serde_json::to_vec(&packet(&key,"Windows PC",52638,true)).unwrap())),
            stop:Default::default(),
        };
        let cache=Mutex::new(PeerCache::default());
        let p=serde_json::from_slice(&probe.probe(&public_id(&key)).unwrap()).unwrap();
        assert!(observe_datagram(p,"192.168.1.2:50123".parse().unwrap(),"other",Some(&cache)));
        assert_eq!(cache.into_inner().unwrap().into_peers()[0].address.port(),52638);
        probe.stop.store(true,Ordering::Release);
        assert!(probe.probe(&public_id(&key)).is_none());
    }
    #[test]
    fn restricted_port_falls_back_only_for_visible_desktops(){
        for kind in [io::ErrorKind::PermissionDenied,io::ErrorKind::AddrInUse]{
            let (socket,error)=listener_socket(true,||Err(kind.into())).unwrap();
            assert!(socket.is_none());assert_eq!(error.unwrap().kind(),kind);
            assert_eq!(listener_socket(false,||Err(kind.into())).unwrap_err().kind(),kind);
        }
        assert!(listener_socket(true,||Err(io::ErrorKind::OutOfMemory.into())).is_err());
    }
    #[test]
    fn live_updates_preserve_advertised_identity(){
        let key=crate::identity();
        let bytes=serde_json::to_vec(&packet(&key,"old",1234,true)).unwrap();
        let responder=Responder{outbound_only:false,bind_error:None,observed:Default::default(),online:Default::default(),reply:Arc::new(Mutex::new(bytes)),stop:Arc::new(AtomicBool::new(false)),worker:None};
        let hash="a".repeat(64);
        responder.set_avatar(Some(&hash)).unwrap();
        responder.update_advertisement("new",2345).unwrap();
        assert!(responder.update_advertisement("",1234).is_err());
        let info:Discovery=serde_json::from_slice(&responder.reply.lock().unwrap()).unwrap();
        assert_eq!(info.public_key,public_id(&key));
        assert_eq!(info.device_info.name,"new");
        assert_eq!(info.port,2345);
        assert_eq!(info.device_info.sharecraft_avatar_v1,Some(hash));
        responder.set_avatar(None).unwrap();
        assert!(!String::from_utf8(responder.reply.lock().unwrap().clone()).unwrap().contains("sharecraft_avatar"));
    }
    #[test]
    fn os_hint_is_optional_and_omitted_when_hidden() {
        let key = crate::identity();
        let hidden = serde_json::to_value(packet(&key, "", 0, false)).unwrap();
        assert!(hidden["device_info"].get("os").is_none());
        let mut legacy = serde_json::to_value(packet(&key, "peer", 42, true)).unwrap();
        legacy["device_info"].as_object_mut().unwrap().remove("os");
        let peer: Discovery = serde_json::from_value(legacy).unwrap();
        assert_eq!(peer.device_info.kind, platform());
        assert!(peer.device_info.os.is_none());
    }
    #[test]
    fn announcement_uses_advertised_tcp_port_and_never_claims_a_request(){
        let sender=crate::identity();
        let receiver=crate::identity();
        let bytes=serde_json::to_vec(&packet(&sender,"Office PC",52638,true)).unwrap();
        // Use two local datagrams to exercise both send paths without broadcasting in CI.
        let host=Ipv4Addr::LOCALHOST;
        let listener=UdpSocket::bind((host,0)).unwrap();
        listener.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let port=listener.local_addr().unwrap().port();
        send_announcement(host,host,host,port,&bytes).unwrap();
        let cache=Mutex::new(PeerCache::default());
        let id=public_id(&receiver);
        let mut buf=[0;MAX_PACKET];
        for _ in 0..2{
            let (len,from)=listener.recv_from(&mut buf).unwrap();
            let message:Discovery=serde_json::from_slice(&buf[..len]).unwrap();
            assert!(!observe_datagram(message,from,&id,Some(&cache)));
        }
        let peers=cache.into_inner().unwrap().into_peers();
        assert_eq!(peers.len(),1);
        assert_eq!(peers[0].address,"127.0.0.1:52638".parse().unwrap());
        let cache=Mutex::new(PeerCache::default());
        let from=listener.local_addr().unwrap();
        assert!(observe_datagram(Discovery::probe(&sender),from,&id,Some(&cache)));
        assert!(!observe_datagram(packet(&receiver,"self",42,true),from,&id,Some(&cache)));
        assert!(cache.into_inner().unwrap().peers.is_empty());
    }
    #[test] fn network_changes_retry_missing_memberships(){
        let a=Ipv4Addr::new(192,168,1,2);let b=Ipv4Addr::new(10,0,0,2);
        let mut joined=HashSet::from([a]);
        reconcile_memberships(&mut joined,HashSet::from([a,b]),|ip,join|{assert_eq!((ip,join),(b,true));false});
        assert_eq!(joined,HashSet::from([a]));
        reconcile_memberships(&mut joined,HashSet::from([b]),|_,_|true);
        assert_eq!(joined,HashSet::from([b]));
        reconcile_memberships(&mut joined,HashSet::new(),|_,_|true);
        assert!(joined.is_empty());
    }
    #[test] fn cache_updates_expiry_and_hidden() {
        let own = crate::identity(); let other = crate::identity();
        let now = Instant::now();
        let addr = "127.0.0.1:12345".parse().unwrap();
        let mut cache = PeerCache::default();
        cache.observe(packet(&own,"self",42,true),addr,&public_id(&own),now);
        assert!(cache.peers.is_empty());
        cache.observe(packet(&other,"peer",42,true),addr,&public_id(&own),now);
        assert_eq!(cache.peers[&public_id(&other)].address.port(),42);
        cache.observe(packet(&other,"",0,false),addr,&public_id(&own),now);
        assert!(cache.peers.is_empty());
        cache.observe(packet(&other,"peer",42,true),addr,&public_id(&own),now);
        cache.expire(now+EXPIRY);
        assert!(cache.peers.is_empty());
    }
}
