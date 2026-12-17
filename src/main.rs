use sharecraft::{device, envelope, identity, public_id, supported, Session, GROUP};
use sharecraft::{discovery, identity_store, transfer};
use k256::ecdsa::SigningKey;
use zeroize::Zeroizing;
use serde_json::json;
use std::{env, fs::{self, OpenOptions}, io::{self, Write}, net::{TcpListener, TcpStream, UdpSocket}, path::{Path, PathBuf}, time::{Duration, SystemTime, UNIX_EPOCH}};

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
fn key() -> io::Result<SigningKey> {
    let path = identity_store::default_path()?;
    match fs::symlink_metadata(&path) {
        Ok(_) => {
            let password = Zeroizing::new(rpassword::prompt_password("Device identity passphrase: ")?);
            identity_store::load(&path,password.as_bytes())
        }
        Err(e) if e.kind()==io::ErrorKind::NotFound && env::var_os("SHARECRAFT_IDENTITY").is_none() => {
            eprintln!("Using ephemeral identity; run identity-init to retain a device key.");
            Ok(identity())
        }
        Err(e) => Err(e),
    }
}
fn init_identity() -> io::Result<()> {
    let path = identity_store::default_path()?;
    if fs::symlink_metadata(&path).is_ok() { return Err(io::Error::other("identity already exists; refusing to replace")); }
    let a = Zeroizing::new(rpassword::prompt_password("New device identity passphrase (12+ bytes): ")?);
    let b = Zeroizing::new(rpassword::prompt_password("Confirm passphrase: ")?);
    if *a != *b { return Err(io::Error::other("passphrases do not match")); }
    let key = identity();
    identity_store::save_new(&path,&key,a.as_bytes())?;
    println!("Saved encrypted device identity. Public key: {}",public_id(&key));
    log("identity initialized"); Ok(())
}
fn name() -> io::Result<String> {
    let name = env::var("SHARECRAFT_DEVICE_NAME").unwrap_or_else(|_|"ShareCraft".into());
    if name.is_empty() || name.len()>256 || name.chars().any(char::is_control) { return Err(io::Error::other("invalid device name")); }
    Ok(name)
}
fn probe() -> io::Result<()> {
    let peers = discovery::scan(&key()?,Duration::from_secs(5))?;
    for p in &peers {
        println!("{} {} {}",serde_json::to_string(&p.packet.device_info.name).unwrap(),p.address,p.packet.public_key);
    }
    println!("{} unverified peer(s) discovered",peers.len()); log("discovery probe finished"); Ok(())
}
fn prompt(message: &str, expected: &str) -> io::Result<bool> {
    println!("{message}");
    io::stdout().flush()?;
    let mut s=String::new();
    io::stdin().read_line(&mut s)?;
    Ok(s.trim()==expected)
}
fn approve(code: &str) -> io::Result<()> {
    if !prompt(&format!("Verification code: {code}. Compare with peer out of band. Type the matching code to approve:"),code)? {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied,"verification declined"));
    }
    Ok(())
}
fn setup(s:&TcpStream)->io::Result<()> {
    s.set_nodelay(true)?; s.set_read_timeout(Some(Duration::from_secs(120)))?;
    s.set_write_timeout(Some(Duration::from_secs(30)))?; Ok(())
}
fn connect(addr:&str,peer:&str,capability:&str)->io::Result<Session<TcpStream>> {
    let key = key()?;
    let address=addr.parse().map_err(|_|io::Error::other("use numeric IP:port"))?;
    let s=TcpStream::connect_timeout(&address,Duration::from_secs(10))?; setup(&s)?;
    let mut session=Session::handshake(s,&key,true,Some(peer))?;
    log("outgoing handshake authenticated");
    approve(&session.code)?;
    session.send_json(&supported())?;
    let types=session.receive_json()?;
    if types["type"]!="supported_message_types" || !types["data"]["types"].as_array().is_some_and(|a|a.iter().any(|v|v==capability)) {
        return Err(io::Error::other("peer does not advertise requested capability"));
    }
    session.send_json(&device(&name()?))?;
    if session.receive_json()?["type"]!="device_info" { return Err(io::Error::other("invalid device response")); }
    Ok(session)
}
fn send_text(addr:&str, peer:&str, text:&str)->io::Result<()> {
    let mut session=connect(addr,peer,"text_send")?;
    session.send_json(&envelope("text_send",json!({"text":text})))?;
    let reply=session.receive_json()?;
    if reply["type"]!="ack" || reply["data"]["ack"]!=true { return Err(io::Error::other("peer did not acknowledge text")); }
    println!("Text acknowledged"); log("text send acknowledged"); Ok(())
}
fn progress() -> impl FnMut(u64,u64) {
    let mut last = None;
    move |done,total| {
        let pct = if total == 0 {100} else {done.saturating_mul(100)/total};
        if last != Some(pct) { eprintln!("Transfer: {done}/{total} bytes ({pct}%)"); last=Some(pct); }
    }
}
fn send_files(addr:&str,peer:&str,paths:&[PathBuf])->io::Result<()> {
    let plan=transfer::SendPlan::build(paths)?;
    println!("Offering {} files ({} bytes)",plan.request.files.len(),plan.request.validate()?);
    let mut session=connect(addr,peer,"file_send_request")?;
    session.send_json(&plan.offer())?;
    let answer=session.receive_json()?;
    if answer["type"]!="file_send_request_reply" || answer["data"]["accept"]!=true || answer["data"]["compression"]!="none" {
        return Err(io::Error::other("file request rejected or unsupported compression"));
    }
    log("file send approved");
    plan.stream(&mut session,progress())?;
    println!("All advertised bytes sent; v2 has no final delivery receipt.");
    log("file send bytes written"); Ok(())
}
fn handle(s:TcpStream,key:&SigningKey,name:&str,root:Option<&Path>)->io::Result<()> {
    setup(&s)?;
    let mut session=Session::handshake(s,key,false,None)?;
    log("incoming handshake authenticated");
    approve(&session.code)?;
    // Bound control messages before application request, rather than loop forever.
    for _ in 0..16 {
        let msg=session.receive_json()?;
        match msg["type"].as_str() {
            Some("supported_message_types") => {
                if root.is_some() { session.send_json(&supported())?; }
                else { session.send_json(&envelope("supported_message_types",json!({"types":["ack","supported_message_types","device_info","text_send"]})))?; }
            }
            Some("device_info") => session.send_json(&device(name))?,
            Some("file_send_request") => {
                let Some(root)=root else { session.send_json(&transfer::reply(false))?; return Ok(()); };
                let request = match transfer::Request::parse(msg["data"].clone()) {
                    Ok(r)=>r, Err(e)=>{session.send_json(&transfer::reply(false))?; return Err(e);}
                };
                println!("Incoming request: {} files, {} bytes",request.files.len(),request.validate()?);
                for info in &request.files { println!("  {} ({} bytes)",serde_json::to_string(&info.filename).unwrap(),info.size); }
                if !prompt("Type yes to accept this file transfer:","yes")? {
                    session.send_json(&transfer::reply(false))?; log("file receive declined"); return Ok(());
                }
                let stage=match transfer::Staged::prepare(root,request) {
                    Ok(s)=>s,Err(e)=>{session.send_json(&transfer::reply(false))?;return Err(e);}
                };
                session.send_json(&transfer::reply(true))?;
                log("file receive approved");
                let path=stage.receive(&mut session,progress())?;
                println!("Received batch: {}",path.display());
                log("file receive completed"); return Ok(());
            }
            Some("text_send") => {
                let text=msg["data"]["text"].as_str().ok_or_else(||io::Error::other("missing text"))?;
                if !prompt(&format!("Incoming text ({} bytes). Type yes to accept:",text.len()),"yes")? {
                    session.send_json(&envelope("ack",json!({"ack":false})))?;
                    log("text receive declined"); return Ok(());
                }
                println!("Received text: {}",serde_json::to_string(text).unwrap());
                session.send_json(&envelope("ack",json!({"ack":true})))?;
                log("text receive acknowledged"); return Ok(());
            }
            _=>session.send_json(&envelope("ack",json!({"ack":false})))?,
        }
    }
    Err(io::Error::other("too many control messages"))
}
fn receive(addr:&str,root:Option<&Path>,repeat:bool,visible:bool)->io::Result<()> {
    let key=key()?;
    let name=name()?;
    let listener=TcpListener::bind(addr)?;
    let local=listener.local_addr()?;
    if !local.is_ipv4() && visible { return Err(io::Error::other("LAN discovery requires an IPv4 listener")); }
    // Only advertise a wildcard IPv4 listener, not a loopback/interface-only TCP bind.
    if visible && !local.ip().is_unspecified() { return Err(io::Error::other("use 0.0.0.0 for visible mode; use serve-hidden for a specific bind")); }
    let _responder = if visible {
        match discovery::start_responder(&key,&name,local.port()) {
            Ok(r)=>{ log("discovery responder started"); Some(r) }
            Err(e)=>{ eprintln!("Discovery unavailable: {e}; direct IP still works."); log("discovery responder unavailable"); None }
        }
    } else { None };
    println!("Listening on {local} | public key: {}",public_id(&key));
    log("TCP receiver listening");
    loop {
        let (s,_)=listener.accept()?;
        let result=handle(s,&key,&name,root);
        if !repeat { return result; }
        if let Err(e)=result { eprintln!("Transfer failed: {e}"); log("incoming transfer failed"); }
    }
}
fn main() {
    let args:Vec<String>=env::args().collect();
    log("application started");
    let result=match args.get(1).map(String::as_str) {
        Some("doctor")=>doctor(),
        Some("identity-init")=>init_identity(),
        Some("identity-show")=>key().map(|k|println!("{}",public_id(&k))),
        Some("probe")=>probe(),
        Some("send-text") if args.len()==5=>send_text(&args[2],&args[3],&args[4]),
        Some("send-files") if args.len()>=5=>send_files(&args[2],&args[3],&args[4..].iter().map(PathBuf::from).collect::<Vec<_>>()),
        Some("receive-text") if args.len()==3=>receive(&args[2],None,false,false),
        Some("receive") if args.len()==4=>receive(&args[2],Some(Path::new(&args[3])),false,false),
        Some("serve") if args.len()==4=>receive(&args[2],Some(Path::new(&args[3])),true,true),
        Some("serve-hidden") if args.len()==4=>receive(&args[2],Some(Path::new(&args[3])),true,false),
        Some("--version")=>{println!("{}",env!("CARGO_PKG_VERSION"));Ok(())},
        _=>{eprintln!("Usage: sharecraft doctor | identity-init | identity-show | probe | receive-text IP:PORT | receive IP:PORT DIR | serve IP:PORT DIR | serve-hidden IP:PORT DIR | send-text IP:PORT PEER_ID TEXT | send-files IP:PORT PEER_ID PATH... | --version"); Err(io::Error::other("invalid arguments"))}
    };
    if let Err(e)=result { log("operation failed; inspect console error"); eprintln!("ShareCraft: {e}"); std::process::exit(1); }
}
