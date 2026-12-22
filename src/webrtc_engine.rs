//! Experimental non-trickle WebRTC engine. Explicit SDP exchange, no vendor services.
use crate::data_channel::{BinaryChannel,MAX_PACKET};
use bytes::Bytes;
use std::{io,sync::{Arc,atomic::{AtomicBool,Ordering}},time::{Duration,Instant}};
use tokio::{runtime::Handle,sync::mpsc,time::timeout};
pub type IceServer=webrtc::ice_transport::ice_server::RTCIceServer;
use webrtc::{api::APIBuilder,data_channel::{RTCDataChannel,data_channel_message::DataChannelMessage,data_channel_init::RTCDataChannelInit,data_channel_state::RTCDataChannelState},peer_connection::{RTCPeerConnection,configuration::RTCConfiguration,policy::ice_transport_policy::RTCIceTransportPolicy,sdp::session_description::RTCSessionDescription},ice_transport::ice_server::RTCIceServer};
const LABEL:&str="sharecraft_binary_v1";
const SDP_LIMIT:usize=64*1024;
const QUEUE:usize=64;
const BUFFER_LIMIT:usize=256*1024;
fn error(e:impl std::fmt::Display)->io::Error{io::Error::other(e.to_string())}
fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"invalid WebRTC channel or SDP")}
fn remaining(until:Instant)->io::Result<Duration>{
    let left=until.saturating_duration_since(Instant::now());
    if left.is_zero(){Err(io::ErrorKind::TimedOut.into())}else{Ok(left)}
}
fn validate_relay_servers(servers:&[RTCIceServer])->io::Result<()>{
    // A relay policy must not silently accept STUN-only or mixed server lists.
    if servers.is_empty()||servers.iter().any(|s|s.urls.is_empty()||s.urls.iter().any(|u|!u.starts_with("turn:")&&!u.starts_with("turns:"))||s.username.is_empty()||s.credential.is_empty()){
        return Err(io::Error::new(io::ErrorKind::InvalidInput,"relay-only WebRTC requires authenticated TURN servers only"));
    }
    Ok(())
}
pub struct Peer{pc:Arc<RTCPeerConnection>,relay_only:bool}
impl Peer{
    /// No STUN or TURN servers by default. Caller supplies explicitly configured servers.
    pub async fn new(servers:Vec<RTCIceServer>)->io::Result<Self>{
        Self::with_policy(servers,RTCIceTransportPolicy::All).await
    }
    pub(crate) async fn with_policy(servers:Vec<RTCIceServer>,policy:RTCIceTransportPolicy)->io::Result<Self>{
        if servers.len()>8||servers.iter().any(|s|s.urls.len()>8||s.urls.iter().any(|u|u.len()>1024)){return Err(invalid());}
        let relay_only=policy==RTCIceTransportPolicy::Relay;
        if relay_only{validate_relay_servers(&servers)?;}
        Self::build(APIBuilder::new(),servers,policy).await
    }
    async fn build(builder:APIBuilder,servers:Vec<RTCIceServer>,policy:RTCIceTransportPolicy)->io::Result<Self>{
        let relay_only=policy==RTCIceTransportPolicy::Relay;
        let api=builder.build();
        let pc=api.new_peer_connection(RTCConfiguration{ice_servers:servers,ice_transport_policy:policy,..Default::default()}).await.map_err(error)?;
        Ok(Self{pc:Arc::new(pc),relay_only})
    }
    pub async fn create_channel(&self)->io::Result<Channel>{
        let dc=self.pc.create_data_channel(LABEL,Some(RTCDataChannelInit{ordered:Some(true),..Default::default()})).await.map_err(error)?;
        Ok(Channel::attach(dc))
    }
    /// Install before applying the remote offer. Additional channels are closed.
    pub fn incoming_channel(&self)->mpsc::Receiver<Channel>{self.incoming_channel_on(&Handle::current())}
    pub fn incoming_channel_on(&self,runtime:&Handle)->mpsc::Receiver<Channel>{
        let _entered=runtime.enter();
        let (tx,rx)=mpsc::channel(1);
        let claimed=Arc::new(AtomicBool::new(false));
        self.pc.on_data_channel(Box::new(move|dc|{
            let tx=tx.clone();let claimed=claimed.clone();
            Box::pin(async move{
                if dc.label()!=LABEL||!dc.ordered()||claimed.swap(true,Ordering::AcqRel){
                    let _=dc.close().await;return;
                }
                let channel=Channel::attach(dc.clone());
                if tx.try_send(channel).is_err(){let _=dc.close().await;}
            })
        }));
        rx
    }
    async fn local(&self,offer:bool)->io::Result<String>{
        timeout(Duration::from_secs(30),async{
            let desc=if offer{self.pc.create_offer(None).await}else{self.pc.create_answer(None).await}.map_err(error)?;
            let mut gather=self.pc.gathering_complete_promise().await;
            self.pc.set_local_description(desc).await.map_err(error)?;
            let _=gather.recv().await;
            let desc=self.pc.local_description().await.ok_or_else(invalid)?;
            // Signaling carries complete SDP only. No later trickle candidates can rescue an empty offer.
            let mut candidates=desc.sdp.lines().filter(|line|line.starts_with("a=candidate:")).peekable();
            if candidates.peek().is_none(){
                return Err(io::Error::new(io::ErrorKind::AddrNotAvailable,"No WebRTC candidates. Check network interfaces and TURN settings."));
            }
            if self.relay_only{
                if candidates.any(|line|{let fields:Vec<_>=line.split_ascii_whitespace().collect();fields.get(6)!=Some(&"typ")||fields.get(7)!=Some(&"relay")}){return Err(invalid());}
            }
            let json=serde_json::to_string(&desc).map_err(error)?;
            if json.len()>SDP_LIMIT{return Err(invalid());}Ok(json)
        }).await.map_err(|_|io::Error::from(io::ErrorKind::TimedOut))?
    }
    pub async fn offer(&self)->io::Result<String>{self.local(true).await}
    pub async fn answer(&self)->io::Result<String>{self.local(false).await}
    pub async fn remote(&self,json:&str)->io::Result<()>{
        if json.is_empty()||json.len()>SDP_LIMIT{return Err(invalid());}
        let desc:RTCSessionDescription=serde_json::from_str(json).map_err(error)?;
        timeout(Duration::from_secs(30),self.pc.set_remote_description(desc)).await.map_err(|_|io::Error::from(io::ErrorKind::TimedOut))?.map_err(error)
    }
    pub async fn close(&self)->io::Result<()>{self.pc.close().await.map_err(error)}
}
pub struct Channel{
    dc:Arc<RTCDataChannel>,rx:mpsc::Receiver<Vec<u8>>,failed:Arc<AtomicBool>,runtime:Handle,
}
impl Channel{
    fn attach(dc:Arc<RTCDataChannel>)->Self{
        let (tx,rx)=mpsc::channel(QUEUE);
        let failed=Arc::new(AtomicBool::new(false));let flag=failed.clone();
        dc.on_message(Box::new(move|message:DataChannelMessage|{
            let flag=flag.clone();let tx=tx.clone();
            Box::pin(async move{
                if message.is_string||message.data.is_empty()||message.data.len()>MAX_PACKET||
                    tx.try_send(message.data.to_vec()).is_err(){flag.store(true,Ordering::Release);}
            })
        }));
        Self{dc,rx,failed,runtime:Handle::current()}
    }
    pub async fn wait_open(&self)->io::Result<()>{
        timeout(Duration::from_secs(30),async{
            loop{
                match self.dc.ready_state(){
                    RTCDataChannelState::Open=>return Ok(()),
                    RTCDataChannelState::Closing|RTCDataChannelState::Closed=>return Err(io::ErrorKind::BrokenPipe.into()),
                    _=>tokio::time::sleep(Duration::from_millis(10)).await,
                }
            }
        }).await.map_err(|_|io::Error::from(io::ErrorKind::TimedOut))?
    }
    fn usable(&self)->io::Result<()>{
        if self.failed.load(Ordering::Acquire)||self.dc.ready_state()!=RTCDataChannelState::Open{return Err(io::ErrorKind::BrokenPipe.into());}Ok(())
    }
}
// Blocking adapter must run on a non-runtime worker (e.g. spawn_blocking).
impl BinaryChannel for Channel{
    fn send_binary(&mut self,packet:&[u8],until:Instant)->io::Result<()>{
        self.usable()?;
        if packet.is_empty()||packet.len()>MAX_PACKET{return Err(invalid());}
        let result=self.runtime.block_on(async{
            timeout(remaining(until)?,async{
                while self.dc.buffered_amount().await>BUFFER_LIMIT{
                    self.usable()?;tokio::time::sleep(Duration::from_millis(5)).await;
                }
                let n=self.dc.send(&Bytes::copy_from_slice(packet)).await.map_err(error)?;
                if n!=packet.len(){return Err(invalid());}Ok(())
            }).await.map_err(|_|io::Error::from(io::ErrorKind::TimedOut))?
        });
        if result.is_err(){self.failed.store(true,Ordering::Release);}result
    }
    fn flush_binary(&mut self,until:Instant)->io::Result<()>{
        self.runtime.block_on(async{
            timeout(remaining(until)?,async{
                loop{
                    if self.failed.load(Ordering::Acquire){return Err(io::ErrorKind::BrokenPipe.into());}
                    if self.dc.buffered_amount().await==0{return Ok(());}
                    self.usable()?;
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            }).await.map_err(|_|io::Error::from(io::ErrorKind::TimedOut))?
        })
    }
    fn receive_binary(&mut self,limit:usize,until:Instant)->io::Result<Option<Vec<u8>>>{
        loop{
            if self.failed.load(Ordering::Acquire){return Err(io::ErrorKind::BrokenPipe.into());}
            match self.rx.try_recv(){
                Ok(packet) if packet.len()<=limit=>return Ok(Some(packet)),
                Ok(_)=>return Err(invalid()),
                Err(mpsc::error::TryRecvError::Disconnected)=>return Ok(None),
                Err(mpsc::error::TryRecvError::Empty)=>{}
            }
            self.usable()?;
            let left=remaining(until)?.min(Duration::from_millis(25));
            match self.runtime.block_on(timeout_on_runtime(&mut self.rx,left)){
                Some(Some(packet)) if packet.len()<=limit=>return Ok(Some(packet)),
                Some(Some(_))=>return Err(invalid()),
                Some(None)=>return Ok(None),
                None=>continue,
            }
        }
    }
}
async fn timeout_on_runtime(rx:&mut mpsc::Receiver<Vec<u8>>,left:Duration)->Option<Option<Vec<u8>>>{
    timeout(left,rx.recv()).await.ok()
}
#[cfg(test)]
mod tests{
    use super::*;
    #[tokio::test(flavor="multi_thread",worker_threads=2)]
    async fn encrypted_session_over_real_webrtc(){
        let a=Peer::new(vec![]).await.unwrap();let b=Peer::new(vec![]).await.unwrap();
        encrypted_roundtrip(a,b,false).await;
    }
    // Exercise ICE, DTLS, SCTP and the application session even on loopback-only CI hosts.
    #[tokio::test(flavor="multi_thread",worker_threads=2)]
    async fn encrypted_session_over_virtual_network(){
        use webrtc::{api::setting_engine::SettingEngine,util::vnet::{net::{Net,NetConfig},router::{Router,RouterConfig}}};
        let router=Arc::new(tokio::sync::Mutex::new(Router::new(RouterConfig{
            cidr:"192.0.2.0/24".into(),..Default::default()
        }).unwrap()));
        let mut peers=Vec::new();
        for address in ["192.0.2.11","192.0.2.12"]{
            let net=Arc::new(Net::new(Some(NetConfig{static_ips:vec![address.into()],..Default::default()})));
            let nic=net.get_nic().unwrap();
            router.lock().await.add_net(nic.clone()).await.unwrap();
            nic.lock().await.set_router(router.clone()).await.unwrap();
            let mut settings=SettingEngine::default();
            settings.set_vnet(Some(net));
            peers.push(Peer::build(APIBuilder::new().with_setting_engine(settings),vec![],RTCIceTransportPolicy::All).await.unwrap());
        }
        router.lock().await.start().await.unwrap();
        encrypted_roundtrip(peers.pop().unwrap(),peers.pop().unwrap(),false).await;
        router.lock().await.stop().await.unwrap();
    }
    // Invoked explicitly by the isolated coturn CI fixture; ordinary cargo test
    // never starts or contacts an external relay.
    #[tokio::test(flavor="multi_thread",worker_threads=2)]
    #[ignore="requires an explicitly configured local coturn fixture"]
    async fn encrypted_session_over_turn_relay_only(){
        let mut config=crate::remote_config::RemoteConfig::default();
        config.enabled=true;
        config.endpoint=Some("127.0.0.1:52639".parse().unwrap());
        config.server_name="localhost".into();
        let url=std::env::var("SHARECRAFT_TURN_URL").expect("fixture URL");
        let user=std::env::var("SHARECRAFT_TURN_USERNAME").expect("fixture username");
        let password=std::env::var("SHARECRAFT_TURN_PASSWORD").expect("fixture password");
        let servers=config.ice_servers_with_turn(&url,&user,&password).unwrap();
        let a=Peer::with_policy(servers.clone(),RTCIceTransportPolicy::Relay).await.unwrap();
        let b=Peer::with_policy(servers,RTCIceTransportPolicy::Relay).await.unwrap();
        encrypted_roundtrip(a,b,true).await;
    }
    fn assert_relay_sdp(json:&str){
        let desc:RTCSessionDescription=serde_json::from_str(json).unwrap();
        let candidates:Vec<_>=desc.sdp.lines().filter(|line|line.starts_with("a=candidate:")).collect();
        assert!(!candidates.is_empty(),"no relay candidates gathered");
        assert!(candidates.iter().all(|line|line.contains(" typ relay")),"non-relay candidate advertised");
    }
    async fn encrypted_roundtrip(a:Peer,b:Peer,relay_only:bool){
        let mut incoming=b.incoming_channel();
        let ca=a.create_channel().await.unwrap();
        let offer=a.offer().await.unwrap();
        if relay_only{assert_relay_sdp(&offer);}
        b.remote(&offer).await.unwrap();
        let answer=b.answer().await.unwrap();
        if relay_only{assert_relay_sdp(&answer);}
        a.remote(&answer).await.unwrap();
        let cb=timeout(Duration::from_secs(30),incoming.recv()).await.unwrap().unwrap();
        ca.wait_open().await.unwrap();cb.wait_open().await.unwrap();
        let ak=crate::identity();let bk=crate::identity();let aid=crate::public_id(&ak);let bid=crate::public_id(&bk);
        let server=tokio::task::spawn_blocking(move||{
            let stream=crate::data_channel::Stream::new(cb,Duration::from_secs(60),Duration::from_secs(30)).unwrap();
            let mut s=crate::Session::handshake(stream,&bk,false,Some(&aid)).unwrap();
            assert_eq!(s.receive().unwrap(),vec![7;65536]);s.send(b"reply").unwrap();s.code
        });
        let client=tokio::task::spawn_blocking(move||{
            let stream=crate::data_channel::Stream::new(ca,Duration::from_secs(60),Duration::from_secs(30)).unwrap();
            let mut s=crate::Session::handshake(stream,&ak,true,Some(&bid)).unwrap();
            s.send(&vec![7;65536]).unwrap();assert_eq!(s.receive().unwrap(),b"reply");s.code
        });
        assert_eq!(client.await.unwrap(),server.await.unwrap());
        // The encrypted exchange and matching SAS above are the assertions.
        // Closing the first peer can already tear down the other SCTP association;
        // the second close may report a reset in a non-Established state.
        timeout(Duration::from_secs(5),a.close()).await.unwrap().unwrap();
        let _=timeout(Duration::from_secs(5),b.close()).await.unwrap();
    }
}

#[cfg(test)]
mod relay_policy_tests{
    use super::*;
    #[test]fn relay_requires_authenticated_turn_only(){
        let turn=RTCIceServer{urls:vec!["turn:127.0.0.1:3478".into()],username:"fixture".into(),credential:"fixture".into(),..Default::default()};
        assert!(validate_relay_servers(&[turn.clone()]).is_ok());
        assert!(validate_relay_servers(&[]).is_err());
        let mut mixed=turn.clone();mixed.urls.push("stun:example.org".into());
        assert!(validate_relay_servers(&[mixed]).is_err());
        let mut anonymous=turn;anonymous.credential.clear();assert!(validate_relay_servers(&[anonymous]).is_err());
    }
}
