//! Single desktop instance per private configuration root.
//! OS file lock determines ownership; loopback IPC authenticates both ends.
//! No receiver approval, key unlock, or transfer operation is exposed over IPC.
use hmac::{Hmac,Mac};
use rand_core::{OsRng,RngCore};
use sha2::Sha256;
use std::{
    fs::{self,File,OpenOptions,TryLockError},io::{self,Read,Write},
    net::{Ipv4Addr,SocketAddr,SocketAddrV4,TcpListener,TcpStream},
    path::{Path,PathBuf},sync::{Arc,atomic::{AtomicBool,Ordering},mpsc::{self,Receiver,SyncSender}},
    thread,time::{Duration,Instant}
};
use zeroize::Zeroizing;

const MAX_BODY:usize=1024*1024;
const MAX_PATHS:usize=1024;
const MAGIC:&[u8;8]=b"SCIPC001";
type Key=Zeroizing<[u8;32]>;
type HmacSha256=Hmac<Sha256>;
fn invalid(message:&str)->io::Error{io::Error::new(io::ErrorKind::InvalidData,message)}
fn random()->io::Result<Key>{
    let mut out=Zeroizing::new([0u8;32]);
    OsRng.try_fill_bytes(&mut *out).map_err(|_|io::Error::other("OS randomness unavailable"))?;
    Ok(out)
}
fn mac(key:&[u8],label:&[u8],parts:&[&[u8]])->HmacSha256{
    let mut m=HmacSha256::new_from_slice(key).expect("HMAC accepts 32-byte key");
    m.update(MAGIC);m.update(label);
    for p in parts{m.update(p);}
    m
}
fn check_regular(path:&Path)->io::Result<bool>{
    match fs::symlink_metadata(path){
        Ok(m) if m.is_file()&&!m.file_type().is_symlink()=>Ok(true),
        Ok(_)=>Err(invalid("instance state path is not a regular file")),
        Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(false),
        Err(e)=>Err(e),
    }
}
pub(crate) fn private_dir(root:&Path)->io::Result<PathBuf>{
    fs::create_dir_all(root)?;
    let dir=root.join("desktop-instance");
    let builder=fs::DirBuilder::new();
    #[cfg(unix)] let builder={use std::os::unix::fs::DirBuilderExt;let mut b=builder;b.mode(0o700);b};
    match builder.create(&dir){Ok(())=>{},Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e)}
    let m=fs::symlink_metadata(&dir)?;
    if !m.is_dir()||m.file_type().is_symlink(){return Err(invalid("instance directory must be private and not a symlink"));}
    #[cfg(unix)]{
        use std::os::unix::fs::PermissionsExt;
        if m.permissions().mode()&0o077!=0{return Err(invalid("instance directory permissions must be 0700"));}
    }
    Ok(dir)
}
fn acquire(dir:&Path)->io::Result<Option<File>>{
    let path=dir.join("owner.lock");
    check_regular(&path)?;
    let mut opts=OpenOptions::new();opts.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;opts.mode(0o600);}
    let lock=opts.open(path)?;
    match lock.try_lock(){
        Ok(())=>Ok(Some(lock)),
        Err(TryLockError::WouldBlock)=>Ok(None),
        Err(TryLockError::Error(e))=>Err(e),
    }
}
fn endpoint_write(path:&Path,port:u16,key:&Key)->io::Result<()>{
    check_regular(path)?;
    let dir=path.parent().ok_or_else(||invalid("instance endpoint parent missing"))?;
    let mut tmp=tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(MAGIC)?;tmp.write_all(&port.to_be_bytes())?;tmp.write_all(&key[..])?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e|e.error)?;Ok(())
}
fn endpoint_read(path:&Path)->io::Result<(SocketAddr,Key)>{
    if !check_regular(path)?{return Err(io::Error::new(io::ErrorKind::NotFound,"primary is starting"));}
    let mut file=File::open(path)?;
    #[cfg(unix)]{
        use std::os::unix::fs::PermissionsExt;
        if file.metadata()?.permissions().mode()&0o077!=0{return Err(invalid("instance endpoint is not private"));}
    }
    let mut header=[0;10];file.read_exact(&mut header)?;
    if &header[..8]!=MAGIC{return Err(invalid("unsupported instance protocol"));}
    let port=u16::from_be_bytes([header[8],header[9]]);
    if port==0{return Err(invalid("invalid instance port"));}
    let mut key=Zeroizing::new([0;32]);file.read_exact(&mut key[..])?;
    let mut extra=[0];if file.read(&mut extra)?!=0{return Err(invalid("invalid instance endpoint length"));}
    Ok((SocketAddrV4::new(Ipv4Addr::LOCALHOST,port).into(),key))
}
// Native path bytes remain reversible even for non-UTF8 Unix filenames and
// Windows UTF-16 with unpaired surrogates. No paths are written into endpoint state.
#[cfg(unix)]
fn path_bytes(path:&Path)->Vec<u8>{use std::os::unix::ffi::OsStrExt;path.as_os_str().as_bytes().to_vec()}
#[cfg(unix)]
fn native_path(bytes:&[u8])->io::Result<PathBuf>{
    use std::os::unix::ffi::OsStrExt;
    if bytes.contains(&0){return Err(invalid("NUL in path"));}
    Ok(PathBuf::from(std::ffi::OsStr::from_bytes(bytes)))
}
#[cfg(windows)]
fn path_bytes(path:&Path)->Vec<u8>{use std::os::windows::ffi::OsStrExt;path.as_os_str().encode_wide().flat_map(u16::to_le_bytes).collect()}
#[cfg(windows)]
fn native_path(bytes:&[u8])->io::Result<PathBuf>{
    use std::os::windows::ffi::OsStringExt;
    if bytes.len()%2!=0{return Err(invalid("invalid UTF-16 path"));}
    let units:Vec<_>=bytes.chunks_exact(2).map(|x|u16::from_le_bytes([x[0],x[1]])).collect();
    if units.contains(&0){return Err(invalid("NUL in path"));}
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&units)))
}
fn encode(paths:&[PathBuf])->io::Result<Vec<u8>>{
    if paths.len()>MAX_PATHS{return Err(invalid("too many launch paths"));}
    let mut data=(paths.len() as u32).to_be_bytes().to_vec();
    for path in paths{
        if !path.is_absolute(){return Err(invalid("launch paths must be absolute"));}
        let bytes=path_bytes(path);
        if bytes.is_empty()||bytes.len()>MAX_BODY||data.len()+4+bytes.len()>MAX_BODY{return Err(invalid("launch request too large"));}
        data.extend_from_slice(&(bytes.len() as u32).to_be_bytes());data.extend_from_slice(&bytes);
    }
    Ok(data)
}
fn number(data:&mut &[u8])->io::Result<usize>{
    let mut n=[0;4];data.read_exact(&mut n)?;Ok(u32::from_be_bytes(n) as usize)
}
fn decode(mut data:&[u8])->io::Result<Vec<PathBuf>>{
    if data.len()>MAX_BODY{return Err(invalid("launch request too large"));}
    let count=number(&mut data)?;
    if count>MAX_PATHS{return Err(invalid("too many launch paths"));}
    let mut paths=Vec::with_capacity(count);
    for _ in 0..count{
        let len=number(&mut data)?;
        if len==0||len>data.len(){return Err(invalid("invalid path length"));}
        let (bytes,rest)=data.split_at(len);data=rest;
        let path=native_path(bytes)?;
        if !path.is_absolute(){return Err(invalid("relative IPC path"));}
        if !paths.contains(&path){paths.push(path);}
    }
    if !data.is_empty(){return Err(invalid("trailing launch bytes"));}
    Ok(paths)
}
// Nonblocking socket I/O with an absolute per-request deadline: a local client
// cannot hold the one listener indefinitely with slow partial reads.
struct Wire{socket:TcpStream,deadline:Instant}
impl Wire{
    fn new(socket:TcpStream)->io::Result<Self>{
        socket.set_nonblocking(true)?;Ok(Self{socket,deadline:Instant::now()+Duration::from_secs(2)})
    }
    fn check(&self)->io::Result<()>{
        if Instant::now()>=self.deadline{Err(io::Error::new(io::ErrorKind::TimedOut,"instance request timed out"))}else{Ok(())}
    }
}
impl Read for Wire{
    fn read(&mut self,b:&mut [u8])->io::Result<usize>{
        loop{self.check()?;match self.socket.read(b){
            Err(e) if e.kind()==io::ErrorKind::WouldBlock=>thread::sleep(Duration::from_millis(5)),
            Err(e) if e.kind()==io::ErrorKind::Interrupted=>continue,
            result=>return result,
        }}
    }
}
impl Write for Wire{
    fn write(&mut self,b:&[u8])->io::Result<usize>{
        loop{self.check()?;match self.socket.write(b){
            Err(e) if e.kind()==io::ErrorKind::WouldBlock=>thread::sleep(Duration::from_millis(5)),
            Err(e) if e.kind()==io::ErrorKind::Interrupted=>continue,
            result=>return result,
        }}
    }
    fn flush(&mut self)->io::Result<()>{Ok(())}
}
fn receive(socket:TcpStream,key:&Key,queue:&SyncSender<Vec<PathBuf>>)->io::Result<()>{
    let mut wire=Wire::new(socket)?;
    let mut client=[0;32];wire.read_exact(&mut client)?;
    let server=random()?;
    let proof=mac(&key[..],b"server",&[&client,&server[..]]).finalize().into_bytes();
    wire.write_all(&server[..])?;wire.write_all(&proof)?;
    let mut size=[0;4];wire.read_exact(&mut size)?;
    let len=u32::from_be_bytes(size) as usize;
    if !(4..=MAX_BODY).contains(&len){return Err(invalid("invalid instance request size"));}
    let mut body=vec![0;len];wire.read_exact(&mut body)?;
    let mut tag=[0;32];wire.read_exact(&mut tag)?;
    mac(&key[..],b"client",&[&client,&server[..],&size,&body]).verify_slice(&tag).map_err(|_|invalid("instance authentication failed"))?;
    // A probe is authenticated like a launch but never raises a window or
    // takes a queue slot. Its first four bytes exceed any valid path count.
    let status=[if body==b"PING" || queue.try_send(decode(&body)?).is_ok(){1}else{0}];
    let ack=mac(&key[..],b"ack",&[&client,&server[..],&tag,&status]).finalize().into_bytes();
    wire.write_all(&status)?;wire.write_all(&ack)?;Ok(())
}
fn send(address:SocketAddr,key:&Key,body:&[u8])->io::Result<bool>{
    let mut wire=Wire::new(TcpStream::connect_timeout(&address,Duration::from_millis(500))?)?;
    let client=random()?;wire.write_all(&client[..])?;
    let mut server=[0;32];let mut proof=[0;32];
    wire.read_exact(&mut server)?;wire.read_exact(&mut proof)?;
    // Do not send paths to a stale or unrelated loopback listener.
    mac(&key[..],b"server",&[&client[..],&server]).verify_slice(&proof).map_err(|_|invalid("primary identity mismatch"))?;
    let size=(body.len() as u32).to_be_bytes();
    let tag=mac(&key[..],b"client",&[&client[..],&server,&size,body]).finalize().into_bytes();
    wire.write_all(&size)?;wire.write_all(body)?;wire.write_all(&tag)?;
    let mut status=[0];let mut ack=[0;32];wire.read_exact(&mut status)?;wire.read_exact(&mut ack)?;
    mac(&key[..],b"ack",&[&client[..],&server,&tag,&status]).verify_slice(&ack).map_err(|_|invalid("instance acknowledgement invalid"))?;
    Ok(status==[1])
}
pub fn probe(root:&Path)->io::Result<()>{
    let (address,key)=endpoint_read(&root.join("desktop-instance").join("endpoint"))?;
    if send(address,&key,b"PING")?{Ok(())}else{Err(invalid("instance probe rejected"))}
}
pub enum Start{Primary(Primary),Forwarded}
pub struct Primary{
    // Never unlink owner.lock; lock lifetime, not filename existence, determines ownership.
    _lock:File,endpoint:PathBuf,stop:Arc<AtomicBool>,worker:Option<thread::JoinHandle<()>>,
    queue:Receiver<Vec<PathBuf>>,
}
impl Primary{
    fn start(lock:File,endpoint:PathBuf)->io::Result<Self>{
        let listener=TcpListener::bind((Ipv4Addr::LOCALHOST,0))?;listener.set_nonblocking(true)?;
        let key=random()?;
        endpoint_write(&endpoint,listener.local_addr()?.port(),&key)?;
        let (tx,queue)=mpsc::sync_channel(8);
        let stop=Arc::new(AtomicBool::new(false));let flag=stop.clone();
        let worker=thread::Builder::new().name("desktop-instance".into()).spawn(move||{
            while !flag.load(Ordering::Acquire){
                match listener.accept(){
                    Ok((socket,_))=>{let _=receive(socket,&key,&tx);}
                    Err(e) if e.kind()==io::ErrorKind::WouldBlock=>thread::sleep(Duration::from_millis(20)),
                    Err(e) if e.kind()==io::ErrorKind::Interrupted=>continue,
                    Err(_)=>break,
                }
            }
        });
        match worker{
            Ok(worker)=>Ok(Self{_lock:lock,endpoint,stop,worker:Some(worker),queue}),
            Err(e)=>{let _=fs::remove_file(endpoint);Err(e)}
        }
    }
    pub fn try_recv(&self)->Option<Vec<PathBuf>>{self.queue.try_recv().ok()}
}
impl Drop for Primary{
    fn drop(&mut self){
        self.stop.store(true,Ordering::Release);
        if let Some(worker)=self.worker.take(){let _=worker.join();}
        // Still holding lock, so a later primary cannot have replaced endpoint.
        let _=fs::remove_file(&self.endpoint);
    }
}
pub fn start(root:&Path,paths:&[PathBuf])->io::Result<Start>{
    let body=encode(paths)?;
    let dir=private_dir(root)?;
    let endpoint=dir.join("endpoint");
    if let Some(lock)=acquire(&dir)?{return Primary::start(lock,endpoint).map(Start::Primary);}
    // A concurrent primary may be between taking the lock and publishing its endpoint.
    let until=Instant::now()+Duration::from_secs(3);
    loop{
        if let Ok((address,key))=endpoint_read(&endpoint){
            match send(address,&key,&body){
                Ok(true)=>return Ok(Start::Forwarded),
                Ok(false)=>return Err(io::Error::other("primary launch queue is full; retry later")),
                // Do not retry ambiguous delivery after a request was sent.
                Err(e) if matches!(e.kind(),io::ErrorKind::ConnectionRefused|io::ErrorKind::NotFound)=>{},
                Err(e)=>return Err(e),
            }
        }
        if Instant::now()>=until{return Err(io::Error::other("primary instance unavailable; close it normally or check configuration permissions"));}
        if let Some(lock)=acquire(&dir)?{return Primary::start(lock,endpoint).map(Start::Primary);}
        thread::sleep(Duration::from_millis(50));
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn roundtrip_and_bounds(){
        let path=std::env::current_dir().unwrap().join("a file Ω");
        assert_eq!(decode(&encode(&[path.clone(),path.clone()]).unwrap()).unwrap(),vec![path]);
        assert!(decode(&[0,0,4,1]).is_err());
        assert!(decode(&[0,0,0,0,1]).is_err());
        assert!(encode(&[PathBuf::from("relative")]).is_err());
    }
    #[cfg(unix)]
    #[test]fn non_utf8_path(){
        use std::os::unix::ffi::OsStrExt;
        let path=std::env::current_dir().unwrap().join(std::ffi::OsStr::from_bytes(b"non-\xff"));
        assert_eq!(decode(&encode(&[path.clone()]).unwrap()).unwrap(),vec![path]);
    }
    #[test]fn one_owner_and_forwarding(){
        let dir=tempfile::tempdir().unwrap();
        let Start::Primary(primary)=start(dir.path(),&[]).unwrap()else{panic!("expected primary")};
        probe(dir.path()).unwrap();
        assert!(primary.try_recv().is_none());
        let path=std::env::current_dir().unwrap().join("staged item");
        assert!(matches!(start(dir.path(),&[path.clone()]).unwrap(),Start::Forwarded));
        assert_eq!(primary.try_recv().unwrap(),vec![path]);
        assert!(matches!(start(dir.path(),&[]).unwrap(),Start::Forwarded));
        assert!(primary.try_recv().unwrap().is_empty());
        drop(primary);
        assert!(matches!(start(dir.path(),&[]).unwrap(),Start::Primary(_)));
    }
    #[test]fn child_forward_helper(){
        let Some(root)=std::env::var_os("SHARECRAFT_IPC_TEST_ROOT")else{return;};
        let path=std::env::current_dir().unwrap().join("cross-process staged item");
        assert!(matches!(start(Path::new(&root),&[path]).unwrap(),Start::Forwarded));
    }
    #[test]fn separate_process_forwarding(){
        let dir=tempfile::tempdir().unwrap();
        let Start::Primary(primary)=start(dir.path(),&[]).unwrap()else{panic!("expected primary")};
        let status=std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact","instance::tests::child_forward_helper","--nocapture"])
            .env("SHARECRAFT_IPC_TEST_ROOT",dir.path()).status().unwrap();
        assert!(status.success());
        assert_eq!(primary.try_recv().unwrap(),vec![std::env::current_dir().unwrap().join("cross-process staged item")]);
    }
    #[test]fn wrong_key_rejected(){
        let dir=tempfile::tempdir().unwrap();
        let Start::Primary(primary)=start(dir.path(),&[]).unwrap()else{panic!("expected primary")};
        let (address,_)=endpoint_read(&primary.endpoint).unwrap();
        assert!(send(address,&random().unwrap(),&encode(&[]).unwrap()).is_err());
        assert!(primary.try_recv().is_none());
    }
}
