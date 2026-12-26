//! UI-independent v2 protocol primitives. Discovery is untrusted.
mod advertised_os;
mod display_path;
pub use display_path::display_path;
pub mod discovery;
pub mod lan_server;
#[cfg(feature="signaling-tls")]
pub mod lan_directory;
pub mod identity_store;
pub mod transfer;
pub mod manager;
pub mod state;
pub mod diagnostics;
pub mod signaling;
pub mod signaling_wire;
pub mod signaling_client;
pub mod remote_config;
pub mod data_channel;
#[cfg(feature="webrtc-engine")]
pub mod webrtc_engine;
#[cfg(feature="webrtc-engine")]
pub mod remote_session;
#[cfg(feature="signaling-tls")]
pub mod signaling_tls;
use base64::{engine::general_purpose::STANDARD, Engine};
use blake2::{digest::consts::U16, Blake2b, Blake2b512, Digest};
use chacha20poly1305::{aead::{Aead, KeyInit}, ChaCha20Poly1305, Nonce};
use k256::ecdsa::{signature::hazmat::{PrehashSigner, PrehashVerifier}, Signature, SigningKey, VerifyingKey};
use rand_core::OsRng;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{self, Read, Write};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::{Zeroize,Zeroizing};

pub const GROUP: &str = "239.192.52.63";
pub const PORT: u16 = 52637;
pub const MAX_BLOCK: usize = 65518;
pub const MAX_MESSAGE: usize = 1024 * 1024;
// Permit smaller peer fragments, but bound cryptographic work per message.
const MAX_MESSAGE_RECORDS: usize = 1024;
const MAX_HELLO_BYTES:usize=4096;
pub const TYPES: [&str; 6] = ["ack", "supported_message_types", "device_info", "text_send", "file_send_request", "file_send_request_reply"];

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
fn decode<const N: usize>(s: &str) -> io::Result<[u8; N]> {
    if s.len() != N.div_ceil(3)*4 { return Err(invalid("invalid encoded key length")); }
    STANDARD.decode(s).map_err(|_| invalid("invalid base64"))?.try_into().map_err(|_| invalid("invalid key length"))
}
pub fn identity() -> SigningKey { SigningKey::random(&mut OsRng) }
pub fn public_id(key: &SigningKey) -> String {
    STANDARD.encode(key.verifying_key().to_encoded_point(true).as_bytes())
}
pub fn platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macos", "windows" => "windows", "linux" => "linux",
        _ => "bsd",
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sharecraft_avatar_v1: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Discovery {
    pub request: bool,
    pub supported_versions: Vec<String>,
    pub public_key: String,
    pub port: u16,
    pub device_info: DeviceInfo,
    pub discoverable: bool,
}
impl Discovery {
    pub fn probe(key: &SigningKey) -> Self {
        Self { request: true, supported_versions: vec!["v2".into()], public_key: public_id(key), port: 0,
            device_info: DeviceInfo { name: String::new(), kind: String::new(), os: None, sharecraft_avatar_v1: None }, discoverable: false }
    }
    pub fn valid_peer(&self) -> bool {
        self.discoverable && self.port != 0 && self.supported_versions.iter().any(|v| v == "v2")
            && self.device_info.name.len() <= 1024
            && decode::<33>(&self.public_key).ok().and_then(|p| VerifyingKey::from_sec1_bytes(&p).ok()).is_some()
    }
}

#[derive(Serialize, Deserialize)]
struct Ephemeral { public_key: String, sig: String }
#[derive(Serialize, Deserialize)]
struct Hello {
    #[serde(default, skip_serializing_if = "Option::is_none")] supported_versions: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")] version: Option<String>,
    public_key: String, ecdhe: Ephemeral,
}
fn hash256(input: &[u8]) -> [u8; 32] {
    use blake2::digest::consts::U32;
    Blake2b::<U32>::digest(input).into()
}
fn make_hello(key: &SigningKey, pk: &[u8; 32], client: bool) -> io::Result<Hello> {
    let sig: Signature = key.sign_prehash(&hash256(pk)).map_err(|_| invalid("signing failed"))?;
    Ok(Hello { supported_versions: client.then(|| vec!["v2".into()]), version: (!client).then(|| "v2".into()),
        public_key: public_id(key), ecdhe: Ephemeral { public_key: STANDARD.encode(pk), sig: STANDARD.encode(sig.to_bytes()) } })
}
fn verify_hello(h: &Hello, peer_client: bool) -> io::Result<[u8; 32]> {
    let version_ok = if peer_client { h.supported_versions.as_ref().is_some_and(|v| v.iter().any(|x| x == "v2")) }
        else { h.version.as_deref() == Some("v2") };
    if !version_ok { return Err(invalid("unsupported protocol")); }
    let pk = decode::<32>(&h.ecdhe.public_key)?;
    let id = VerifyingKey::from_sec1_bytes(&decode::<33>(&h.public_key)?).map_err(|_| invalid("invalid identity key"))?;
    let sig = Signature::from_slice(&decode::<64>(&h.ecdhe.sig)?).map_err(|_| invalid("invalid signature"))?;
    let sig = sig.normalize_s().unwrap_or(sig);
    id.verify_prehash(&hash256(&pk), &sig).map_err(|_| invalid("invalid handshake signature"))?;
    Ok(pk)
}
/// libsodium crypto_kx: BLAKE2b-512(q || client_pk || server_pk), split into two keys.
fn derive(shared: &[u8; 32], client: &[u8; 32], server: &[u8; 32]) -> io::Result<([u8; 32], [u8; 32])> {
    if shared.iter().all(|b| *b == 0) { return Err(invalid("invalid X25519 shared secret")); }
    let mut h = Blake2b512::new(); h.update(shared); h.update(client); h.update(server);
    let mut d = h.finalize();
    let rx = d[..32].try_into().unwrap();
    let tx = d[32..].try_into().unwrap();
    d.as_mut_slice().zeroize();
    Ok((rx, tx))
}
pub fn verification_code(sc: &[u8; 32], cs: &[u8; 32]) -> String {
    let mut h = Blake2b::<U16>::new(); h.update(sc); h.update(cs);
    let mut d = h.finalize();
    let a = u64::from_le_bytes(d[..8].try_into().unwrap());
    let b = u64::from_le_bytes(d[8..].try_into().unwrap());
    d.as_mut_slice().zeroize();
    format!("{:06}", (a ^ b) % 1_000_000)
}
pub fn write_record(w: &mut impl Write, data: &[u8]) -> io::Result<()> {
    let len = u16::try_from(data.len()).map_err(|_| invalid("record too large"))?;
    w.write_all(&len.to_be_bytes())?; w.write_all(data)
}
pub fn read_record(r: &mut impl Read) -> io::Result<Vec<u8>> {
    read_record_limited(r,u16::MAX as usize)
}
fn read_record_limited(r:&mut impl Read,limit:usize)->io::Result<Vec<u8>>{
    let mut len=[0;2];r.read_exact(&mut len)?;
    let size=u16::from_be_bytes(len) as usize;
    if size>limit{return Err(invalid("record exceeds context limit"));}
    let mut data=vec![0;size];r.read_exact(&mut data)?;Ok(data)
}
fn increment(n: &mut [u8; 12]) -> io::Result<()> {
    for b in n { *b = b.wrapping_add(1); if *b != 0 { return Ok(()); } }
    Err(invalid("nonce exhausted"))
}
pub struct Session<S> {
    stream: S, rx: ChaCha20Poly1305, tx: ChaCha20Poly1305,
    rn: [u8; 12], tn: [u8; 12], pub peer_id: String, pub code: String, failed: bool,
}
impl<S: Read + Write> Session<S> {
    pub fn handshake(mut stream: S, key: &SigningKey, client: bool, expected_peer: Option<&str>) -> io::Result<Self> {
        let secret = StaticSecret::random_from_rng(OsRng);
        let pk = PublicKey::from(&secret).to_bytes();
        let hello = make_hello(key, &pk, client)?;
        if client { write_record(&mut stream, &serde_json::to_vec(&hello).map_err(io::Error::other)?)?; }
        let remote: Hello = serde_json::from_slice(&read_record_limited(&mut stream,MAX_HELLO_BYTES)?).map_err(io::Error::other)?;
        let remote_pk = verify_hello(&remote, !client)?;
        if pk == remote_pk { return Err(invalid("reflected ephemeral key")); }
        let peer_id = STANDARD.encode(decode::<33>(&remote.public_key)?);
        if expected_peer.is_some_and(|p| p != peer_id) { return Err(invalid("peer identity mismatch")); }
        let shared = secret.diffie_hellman(&PublicKey::from(remote_pk));
        let (sc, cs) = if client { derive(shared.as_bytes(), &pk, &remote_pk)? } else { derive(shared.as_bytes(), &remote_pk, &pk)? };
        let (sc,cs)=(Zeroizing::new(sc),Zeroizing::new(cs));
        // Refuse non-contributory X25519 before responding as a server.
        if !client { write_record(&mut stream, &serde_json::to_vec(&hello).map_err(io::Error::other)?)?; }
        let code = verification_code(&sc, &cs);
        let (r, t) = if client { (&*sc, &*cs) } else { (&*cs, &*sc) };
        let rx = ChaCha20Poly1305::new_from_slice(r).map_err(|_| invalid("invalid rx key"))?;
        let tx = ChaCha20Poly1305::new_from_slice(t).map_err(|_| invalid("invalid tx key"))?;
        Ok(Self { stream, rx, tx, rn: [0; 12], tn: [0; 12], peer_id, code, failed: false })
    }
    pub fn send(&mut self, data: &[u8]) -> io::Result<()> {
        if self.failed { return Err(invalid("session closed after error")); }
        let result = self.send_inner(data); if result.is_err() { self.failed = true; } result
    }
    fn send_inner(&mut self, data: &[u8]) -> io::Result<()> {
        if data.len() > MAX_MESSAGE { return Err(invalid("message too large")); }
        let count = data.len().div_ceil(MAX_BLOCK).max(1);
        for i in 0..count {
            let start = i * MAX_BLOCK;
            let end = (start + MAX_BLOCK).min(data.len());
            let mut plain = Zeroizing::new(vec![u8::from(i + 1 == count)]);
            plain.extend_from_slice(&data[start..end]);
            let cipher = self.tx.encrypt(Nonce::from_slice(&self.tn), plain.as_slice()).map_err(|_| invalid("encryption failed"))?;
            write_record(&mut self.stream, &cipher)?;
            increment(&mut self.tn)?;
        }
        Ok(())
    }
    pub fn receive(&mut self) -> io::Result<Vec<u8>> {
        if self.failed { return Err(invalid("session closed after error")); }
        let result = self.receive_inner(); if result.is_err() { self.failed = true; } result
    }
    fn receive_inner(&mut self) -> io::Result<Vec<u8>> {
        let mut data = Zeroizing::new(Vec::new());
        for _ in 0..MAX_MESSAGE_RECORDS {
            let cipher = read_record(&mut self.stream)?;
            let plain = Zeroizing::new(self.rx.decrypt(Nonce::from_slice(&self.rn), cipher.as_slice()).map_err(|_| invalid("authentication failed"))?);
            increment(&mut self.rn)?;
            let (&flag, chunk) = plain.split_first().ok_or_else(|| invalid("empty frame"))?;
            if flag > 1 || (flag == 0 && chunk.is_empty()) || data.len() + chunk.len() > MAX_MESSAGE {
                return Err(invalid("invalid frame or message limit exceeded"));
            }
            data.extend_from_slice(chunk);
            if flag == 1 { return Ok(std::mem::take(&mut *data)); }
        }
        Err(invalid("message fragment limit exceeded"))
    }
    pub fn flush_transport(&mut self)->io::Result<()> {
        if self.failed{return Err(invalid("session closed after error"));}
        let result=self.stream.flush();if result.is_err(){self.failed=true;}result
    }
    pub fn send_json(&mut self, value: &Value) -> io::Result<()> {
        self.send(&serde_json::to_vec(value).map_err(io::Error::other)?)
    }
    pub fn receive_json(&mut self) -> io::Result<Value> {
        let data=Zeroizing::new(self.receive()?);
        match serde_json::from_slice(&data){
            Ok(value)=>Ok(value),
            Err(error)=>{self.failed=true;Err(io::Error::other(error))}
        }
    }
}
pub fn envelope(kind: &str, data: Value) -> Value { json!({"type":kind,"data":data}) }
pub fn supported() -> Value { envelope("supported_message_types", json!({"types":TYPES})) }
pub fn device(name: &str) -> Value { envelope("device_info", json!({"name":name,"type":platform()})) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn sas_vector() {
        let a = std::array::from_fn(|i| i as u8);
        let b = std::array::from_fn(|i| (i+32) as u8);
        assert_eq!(verification_code(&a,&b),"395838");
    }
    fn hex(s: &str) -> [u8;32] {
        std::array::from_fn(|i| u8::from_str_radix(&s[i*2..i*2+2],16).unwrap())
    }
    #[test] fn libsodium_kx_vector() {
        let secret = StaticSecret::from(hex("cb2f5160fc1f7e05a55ef49d340b48da2e5a78099d53393351cd579dd42503d6"));
        let cp = hex("0e0216223f147143d32615a91189c288c1728cba3cc5f9f621b1026e03d83129");
        let sp = hex("99f4674ecc87c0b8e712f192b8f49e7442a9376b4875967ababa28471019a93e");
        let shared = secret.diffie_hellman(&PublicKey::from(sp));
        let (rx,tx) = derive(shared.as_bytes(),&cp,&sp).unwrap();
        assert_eq!(rx,hex("59f8af2a2061b2e35fd1cbfb708efd27a85c9924e6b83932e8a67c901a9998cb"));
        assert_eq!(tx,hex("17821f6861b0f9ac897981c01cca46b711a0afd09010d3694895333903865af2"));
        assert!(derive(&[0;32],&cp,&sp).is_err());
    }
    #[test] fn records_and_truncation() {
        let mut b = Vec::new(); write_record(&mut b,b"abc").unwrap();
        assert_eq!(b,[0,3,97,98,99]); assert_eq!(read_record(&mut b.as_slice()).unwrap(),b"abc");
        assert!(read_record(&mut &b[..4]).is_err());
        assert!(write_record(&mut Vec::new(),&vec![0;65536]).is_err());
    }
    #[test] fn hello_record_rejects_oversize_without_consuming_body(){
        let mut input=std::io::Cursor::new([vec![0x10,0x01],vec![0;4097]].concat());
        assert!(read_record_limited(&mut input,MAX_HELLO_BYTES).is_err());
        assert_eq!(input.position(),2);
    }
    #[test] fn signed_hello() {
        let mut h=make_hello(&identity(),&[7;32],true).unwrap();
        assert_eq!(verify_hello(&h,true).unwrap(),[7;32]);
        assert!(verify_hello(&h,false).is_err());
        h.ecdhe.public_key=STANDARD.encode([8;32]);
        assert!(verify_hello(&h,true).is_err());
    }
    #[test] fn server_rejects_invalid_peer_before_sending_hello(){
        for (ephemeral,expected) in [([0u8;32],None),([7u8;32],Some("wrong peer"))] {
            let hello=make_hello(&identity(),&ephemeral,true).unwrap();
            let mut input=Vec::new();
            write_record(&mut input, &serde_json::to_vec(&hello).unwrap()).unwrap();
            struct Transcript<'a>{input:std::io::Cursor<Vec<u8>>,output:&'a mut Vec<u8>}
            impl Read for Transcript<'_>{fn read(&mut self,b:&mut[u8])->io::Result<usize>{self.input.read(b)}}
            impl Write for Transcript<'_>{fn write(&mut self,b:&[u8])->io::Result<usize>{self.output.write(b)}fn flush(&mut self)->io::Result<()>{Ok(())}}
            let mut output=Vec::new();
            assert!(Session::handshake(Transcript{input:std::io::Cursor::new(input),output:&mut output},&identity(),false,expected).is_err());
            assert!(output.is_empty());
        }
    }
    fn fixture_session(stream:std::io::Cursor<Vec<u8>>)->Session<std::io::Cursor<Vec<u8>>>{
        Session{stream,rx:ChaCha20Poly1305::new_from_slice(&[7;32]).unwrap(),tx:ChaCha20Poly1305::new_from_slice(&[7;32]).unwrap(),
            rn:[0;12],tn:[0;12],peer_id:String::new(),code:String::new(),failed:false}
    }
    #[test] fn replay_and_fragment_exhaustion_poison_session(){
        let mut sender=fixture_session(std::io::Cursor::new(Vec::new()));
        sender.send(b"one").unwrap();
        let record=sender.stream.into_inner();
        let mut receiver=fixture_session(std::io::Cursor::new([record.clone(),record].concat()));
        assert_eq!(receiver.receive().unwrap(),b"one");
        assert!(receiver.receive().is_err());
        assert!(receiver.send(b"closed").is_err());
        let mut bytes=Vec::new();let mut nonce=[0;12];
        let cipher=ChaCha20Poly1305::new_from_slice(&[7;32]).unwrap();
        for _ in 0..MAX_MESSAGE_RECORDS{
            let frame=cipher.encrypt(Nonce::from_slice(&nonce),&[0,42][..]).unwrap();
            write_record(&mut bytes,&frame).unwrap();increment(&mut nonce).unwrap();
        }
        let mut receiver=fixture_session(std::io::Cursor::new(bytes));
        assert!(receiver.receive().unwrap_err().to_string().contains("fragment limit"));
        assert!(receiver.receive().is_err());
    }
    #[test] fn invalid_authenticated_json_poison_session(){
        let mut sender=fixture_session(std::io::Cursor::new(Vec::new()));
        sender.send(b"not json").unwrap();sender.send_json(&json!({"ok":true})).unwrap();
        let mut receiver=fixture_session(std::io::Cursor::new(sender.stream.into_inner()));
        assert!(receiver.receive_json().is_err());
        assert!(receiver.receive_json().is_err());
        assert!(receiver.send(b"closed").is_err());
    }
    #[test] fn nonce_exhaustion_never_reuses_nonce(){
        let mut session=fixture_session(std::io::Cursor::new(Vec::new()));
        session.tn=[255;12];
        assert!(session.send(b"last").is_err());
        let size=session.stream.get_ref().len();
        assert!(session.send(b"again").is_err());
        assert_eq!(session.stream.get_ref().len(),size);
    }
    #[test] fn tcp_roundtrip() {
        use std::net::{TcpListener,TcpStream};
        use std::time::Duration;
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        let addr=listener.local_addr().unwrap();
        let key=identity(); let id=public_id(&key);
        let worker=std::thread::spawn(move || {
            let (s,_)=listener.accept().unwrap();
            // Slow debug builds in BSD VMs can compete with Argon2 tests.
            s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
            s.set_write_timeout(Some(Duration::from_secs(30))).unwrap();
            s.set_nodelay(true).unwrap();
            let mut server=Session::handshake(s,&key,false,None).unwrap();
            assert_eq!(server.receive().unwrap(),vec![42;MAX_BLOCK+1]);
            assert_eq!(server.receive().unwrap(),Vec::<u8>::new());
            server.send(b"done").unwrap(); server.code
        });
        let s=TcpStream::connect(addr).unwrap();
        // Slow debug builds in BSD VMs can compete with Argon2 tests.
        s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        s.set_write_timeout(Some(Duration::from_secs(30))).unwrap();
        s.set_nodelay(true).unwrap();
        let mut client=Session::handshake(s,&identity(),true,Some(&id)).unwrap();
        client.send(&vec![42;MAX_BLOCK+1]).unwrap(); client.send(b"").unwrap();
        assert_eq!(client.receive().unwrap(),b"done"); assert_eq!(client.code,worker.join().unwrap());
    }
}
