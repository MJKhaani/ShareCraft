use sharecraft::{device, envelope, identity, public_id, supported, Discovery, Session, GROUP, PORT};
use serde_json::json;
use std::{env, fs::{self, OpenOptions}, io::{self, Write}, net::{TcpListener, TcpStream, UdpSocket}, path::PathBuf, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};

fn log_dir() -> PathBuf {
    if let Some(p)=env::var_os("SHARECRAFT_LOG_DIR") { return p.into(); }
    let home=env::var_os("HOME").map(PathBuf::from).unwrap_or_else(env::temp_dir);
    if cfg!(windows) {
        env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(env::temp_dir).join("ShareCraft").join("Logs")
    } else if cfg!(target_os="macos") { home.join("Library/Logs/ShareCraft") }
    else { env::var_os("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(||home.join(".local/state")).join("sharecraft/logs") }
}
fn log(event: &str) {
    let dir=log_dir();
    let result=(|| -> io::Result<()> {
        fs::create_dir_all(&dir)?;
        let path=dir.join("sharecraft.log");
        if fs::metadata(&path).is_ok_and(|m|m.len()>1024*1024) {
            let old=dir.join("sharecraft.log.1");
            if old.exists() { fs::remove_file(&old)?; }
            fs::rename(&path,&old)?;
        }
        let mut options=OpenOptions::new(); options.create(true).append(true);
        #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
        let mut f=options.open(path)?;
        let timestamp=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        writeln!(f,"{timestamp} {event}")
    })();
    if result.is_err() { eprintln!("Warning: could not write diagnostic log"); }
}
fn doctor() -> io::Result<()> {
    println!("ShareCraft {} | {} {}",env!("CARGO_PKG_VERSION"),env::consts::OS,env::consts::ARCH);
    println!("Log directory: {}",log_dir().display());
    fs::create_dir_all(log_dir())?;
    log("doctor started");
    let udp=UdpSocket::bind("0.0.0.0:0")?;
    udp.set_broadcast(true)?;
    udp.set_multicast_ttl_v4(32)?;
    udp.join_multicast_v4(&GROUP.parse().unwrap(),&std::net::Ipv4Addr::UNSPECIFIED)?;
    println!("PASS UDP broadcast and multicast join (local API)");
    let tcp=TcpListener::bind("127.0.0.1:0")?;
    let address=tcp.local_addr()?;
    let _client=TcpStream::connect_timeout(&address,Duration::from_secs(2))?;
    let _accepted=tcp.accept()?;
    println!("PASS TCP loopback");
    println!("NOT CHECKED: firewall reachability from other devices, keychain, desktop integration, WebRTC");
    log("doctor local network checks passed"); Ok(())
}
fn probe() -> io::Result<()> {
    let sock=UdpSocket::bind("0.0.0.0:0")?;
    sock.set_broadcast(true)?; sock.set_multicast_ttl_v4(32)?;
    sock.set_read_timeout(Some(Duration::from_millis(250)))?;
    let key=identity(); let my_id=public_id(&key);
    let payload=serde_json::to_vec(&Discovery::probe(&key)).map_err(io::Error::other)?;
    let multicast=sock.send_to(&payload,(GROUP,PORT));
    let broadcast=sock.send_to(&payload,("255.255.255.255",PORT));
    if multicast.is_err() && broadcast.is_err() { return Err(io::Error::other("both probe sends failed")); }
    let end=Instant::now()+Duration::from_secs(4);
    let mut seen=std::collections::HashSet::new(); let mut buf=[0;8192];
    while Instant::now()<end {
        match sock.recv_from(&mut buf) {
            Ok((n,addr)) => if let Ok(p)=serde_json::from_slice::<Discovery>(&buf[..n]) {
                if p.public_key!=my_id && p.valid_peer() && seen.insert(p.public_key.clone()) {
                    println!("{} {}:{} {}",serde_json::to_string(&p.device_info.name).unwrap(),addr.ip(),p.port,p.public_key);
                }
            },
            Err(e) if matches!(e.kind(),io::ErrorKind::WouldBlock|io::ErrorKind::TimedOut)=>{},
            Err(e)=>return Err(e),
        }
    }
    println!("{} unverified peer(s) discovered",seen.len()); log("discovery probe finished"); Ok(())
}
fn approve(code: &str) -> io::Result<()> {
    println!("Verification code: {code}. Compare with peer out of band. Type the matching code to approve:");
    io::stdout().flush()?; let mut s=String::new(); io::stdin().read_line(&mut s)?;
    if s.trim()!=code { return Err(io::Error::new(io::ErrorKind::PermissionDenied,"verification declined")); } Ok(())
}
fn setup(s:&TcpStream)->io::Result<()> {
    s.set_nodelay(true)?; s.set_read_timeout(Some(Duration::from_secs(120)))?;
    s.set_write_timeout(Some(Duration::from_secs(15)))?; Ok(())
}
fn send_text(addr:&str, peer:&str, text:&str)->io::Result<()> {
    let address=addr.parse().map_err(|_|io::Error::other("use numeric IP:port"))?;
    let s=TcpStream::connect_timeout(&address,Duration::from_secs(10))?; setup(&s)?;
    let mut session=Session::handshake(s,&identity(),true,Some(peer))?;
    approve(&session.code)?;
    session.send_json(&supported())?;
    let types=session.receive_json()?;
    if types["type"]!="supported_message_types" || !types["data"]["types"].as_array().is_some_and(|a|a.iter().any(|v|v=="text_send")) {
        return Err(io::Error::other("peer does not advertise text support"));
    }
    session.send_json(&device("ShareCraft"))?;
    if session.receive_json()?["type"]!="device_info" { return Err(io::Error::other("invalid device response")); }
    session.send_json(&envelope("text_send",json!({"text":text})))?;
    let reply=session.receive_json()?;
    if reply["type"]!="ack" || reply["data"]["ack"]!=true { return Err(io::Error::other("peer did not acknowledge text")); }
    println!("Text acknowledged"); log("text send acknowledged"); Ok(())
}
fn receive_text(addr:&str)->io::Result<()> {
    let key=identity(); let listener=TcpListener::bind(addr)?;
    println!("Listening on {} | public key: {}",listener.local_addr()?,public_id(&key));
    let (s,_)=listener.accept()?; setup(&s)?;
    let mut session=Session::handshake(s,&key,false,None)?;
    approve(&session.code)?;
    loop {
        let msg=session.receive_json()?;
        match msg["type"].as_str() {
            Some("supported_message_types")=>session.send_json(&envelope("supported_message_types",json!({"types":["ack","supported_message_types","device_info","text_send"]})))?,
            Some("device_info")=>session.send_json(&device("ShareCraft"))?,
            Some("file_send_request")=>{ session.send_json(&envelope("file_send_request_reply",json!({"accept":false,"compression":"none"})))?; return Ok(()); }
            Some("text_send")=>{
                let text=msg["data"]["text"].as_str().ok_or_else(||io::Error::other("missing text"))?;
                // JSON escaping prevents terminal control sequences from executing.
                println!("Received text: {}",serde_json::to_string(text).unwrap());
                session.send_json(&envelope("ack",json!({"ack":true})))?;
                log("text receive acknowledged"); return Ok(());
            }
            _=>session.send_json(&envelope("ack",json!({"ack":false})))?,
        }
    }
}
fn main() {
    let args:Vec<String>=env::args().collect();
    log("application started");
    let result=match args.get(1).map(String::as_str) {
        Some("doctor")=>doctor(),
        Some("probe")=>probe(),
        Some("send-text") if args.len()==5=>send_text(&args[2],&args[3],&args[4]),
        Some("receive-text") if args.len()==3=>receive_text(&args[2]),
        Some("--version")=>{println!("{}",env!("CARGO_PKG_VERSION"));Ok(())},
        _=>{eprintln!("Usage: sharecraft doctor | probe | receive-text IP:PORT | send-text IP:PORT PEER_ID TEXT | --version"); Err(io::Error::other("invalid arguments"))}
    };
    if let Err(e)=result { log("operation failed; inspect console error"); eprintln!("ShareCraft: {e}"); std::process::exit(1); }
}
