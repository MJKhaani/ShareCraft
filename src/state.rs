//! Versioned, bounded local configuration and opt-in redacted transfer history.
//! No key material or message content is persisted here.
use crate::manager::{Phase,Snapshot};
use base64::{engine::general_purpose::STANDARD,Engine};
use serde::{Deserialize,Serialize};
use std::{collections::BTreeMap,fs,io::{self,Read,Write},net::SocketAddr,path::{Path,PathBuf},sync::{Arc,Mutex},time::{SystemTime,UNIX_EPOCH}};

const MAX_DOCUMENT: usize=1024*1024;
const MAX_TRUST:usize=256;
const MAX_HISTORY:usize=256;
fn invalid(s:&str)->io::Error{io::Error::new(io::ErrorKind::InvalidData,s)}
fn now()->u64{SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()}
pub fn config_root()->io::Result<PathBuf>{
    if let Some(p)=std::env::var_os("SHARECRAFT_CONFIG_DIR").filter(|p|!p.is_empty()){return Ok(p.into());}
    let home=||std::env::var_os("HOME").map(PathBuf::from).ok_or_else(||invalid("HOME unavailable; set SHARECRAFT_CONFIG_DIR"));
    if cfg!(windows){
        Ok(std::env::var_os("APPDATA").map(PathBuf::from).ok_or_else(||invalid("APPDATA unavailable; set SHARECRAFT_CONFIG_DIR"))?.join("ShareCraft"))
    }else if cfg!(target_os="macos"){
        Ok(home()?.join("Library/Application Support/ShareCraft"))
    }else{
        Ok(std::env::var_os("XDG_CONFIG_HOME").filter(|p|!p.is_empty()).map(PathBuf::from).map(Ok).unwrap_or_else(||home().map(|p|p.join(".config")))?.join("sharecraft"))
    }
}
fn read<T:for<'de> Deserialize<'de>>(path:&Path)->io::Result<Option<T>>{
    let metadata=match fs::symlink_metadata(path){Ok(m)=>m,Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(None),Err(e)=>return Err(e)};
    if !metadata.is_file()||metadata.file_type().is_symlink()||metadata.len()>MAX_DOCUMENT as u64{return Err(invalid("invalid state file"));}
    let mut bytes=Vec::new();fs::File::open(path)?.take((MAX_DOCUMENT+1) as u64).read_to_end(&mut bytes)?;
    if bytes.len()>MAX_DOCUMENT{return Err(invalid("state file too large"));}
    serde_json::from_slice(&bytes).map(Some).map_err(io::Error::other)
}
fn write<T:Serialize>(path:&Path,value:&T)->io::Result<()>{
    let parent=path.parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or_else(||Path::new("."));
    fs::create_dir_all(parent)?;
    if let Ok(m)=fs::symlink_metadata(path){if !m.is_file()||m.file_type().is_symlink(){return Err(invalid("state path is not a regular file"));}}
    let bytes=serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    if bytes.len()>MAX_DOCUMENT{return Err(invalid("state document too large"));}
    let mut file=tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(&bytes)?;file.as_file().sync_all()?;
    file.persist(path).map_err(|e|e.error)?;
    Ok(())
}
fn label_ok(s:&str)->bool{!s.trim().is_empty()&&s.len()<=256&&!s.chars().any(char::is_control)}
pub fn key_ok(s:&str)->bool{
    STANDARD.decode(s).ok().is_some_and(|bytes|bytes.len()==33&&STANDARD.encode(&bytes)==s&&k256::ecdsa::VerifyingKey::from_sec1_bytes(&bytes).is_ok())
}
/// Numeric unicast endpoint, not a wildcard, multicast or broadcast.
pub fn endpoint_ok(a:SocketAddr)->bool{
    if a.port()==0||a.ip().is_unspecified()||a.ip().is_multicast(){return false;}
    if let std::net::IpAddr::V4(ip)=a.ip(){if ip.is_broadcast(){return false;}}
    true
}
fn default_alert_category()->bool{true}
fn default_dark_theme()->bool{true}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct Settings{
    pub version:u32,
    pub device_name:String,
    pub listen:SocketAddr,
    pub discoverable:bool,
    pub download_dir:Option<PathBuf>,
    pub retain_history:bool,
    #[serde(default="default_dark_theme")]
    pub dark_theme:bool,
    #[serde(default)]
    pub neutral_dark:bool,
    #[serde(default)]
    pub log_level:crate::diagnostics::Level,
    #[serde(default)]
    pub check_updates:bool,
    #[serde(default="default_alert_category")]
    pub native_logging:bool,
    #[serde(default)]
    pub background_on_close:bool,
    #[serde(default)]
    pub native_notifications:bool,
    #[serde(default="default_alert_category")]
    pub notify_requests:bool,
    #[serde(default="default_alert_category")]
    pub notify_results:bool,
    #[serde(default,skip_serializing_if="Option::is_none")]
    avatar_rgba:Option<String>,
    #[serde(default)]
    pub avatar_style:u8,
    /// Default to a local account preview unless the user chose initials or a pattern.
    #[serde(default)]
    pub hide_account_photo:bool,
    // Older installations promised local-only photos. New setup defaults to sharing.
    #[serde(default)]
    pub share_avatar:bool,
    #[serde(default)]
    pub hide_avatar_previews:bool,
    #[serde(default)]
    pub lan_contacts:BTreeMap<String,String>,
    #[serde(default)]
    pub auto_refresh_devices:bool,
    #[serde(default="default_scan_seconds")]
    pub scan_seconds:u64,
    #[serde(default)]
    pub sidebar_expanded:bool,
    pub trusted_devices:BTreeMap<String,String>,
    #[serde(default)]
    pub presence_viewers:std::collections::BTreeSet<String>,
    #[serde(default)]
    pub saved_endpoints:BTreeMap<String,SocketAddr>,
    #[serde(default)]
    pub lan_server:Option<crate::lan_server::LanServer>,
    #[serde(default)]
    pub remote:crate::remote_config::RemoteConfig,
}
fn default_scan_seconds()->u64{20}
impl Default for Settings{
    fn default()->Self{Self{version:1,device_name:"ShareCraft".into(),listen:"0.0.0.0:52638".parse().unwrap(),discoverable:false,download_dir:None,retain_history:false,dark_theme:true,neutral_dark:false,check_updates:false,log_level:Default::default(),native_logging:true,background_on_close:false,native_notifications:false,notify_requests:true,notify_results:true,avatar_rgba:None,avatar_style:0,hide_account_photo:false,share_avatar:true,hide_avatar_previews:false,lan_contacts:BTreeMap::new(),auto_refresh_devices:false,scan_seconds:default_scan_seconds(),sidebar_expanded:false,trusted_devices:BTreeMap::new(),presence_viewers:Default::default(),saved_endpoints:BTreeMap::new(),lan_server:None,remote:Default::default()}}
}
impl Settings{
    pub fn same_photo(&self,other:&Self)->bool{
        self.avatar_rgba==other.avatar_rgba && self.hide_account_photo==other.hide_account_photo
    }
    pub fn avatar_pixels(&self)->Option<Vec<u8>>{
        let encoded=self.avatar_rgba.as_ref()?;
        if encoded.len()!=96*96*4/3*4{return None;}
        STANDARD.decode(encoded).ok().filter(|bytes|bytes.len()==96*96*4)
    }
    pub fn set_avatar_pixels(&mut self,pixels:Option<&[u8]>)->io::Result<()>{
        if pixels.is_some_and(|bytes|bytes.len()!=96*96*4){return Err(invalid("invalid avatar dimensions"));}
        self.avatar_rgba=pixels.map(|bytes|STANDARD.encode(bytes));Ok(())
    }
    pub fn validate(&self)->io::Result<()>{
        if self.version!=1{return Err(invalid("unsupported settings schema; file left untouched"));}
        if !label_ok(&self.device_name)||self.listen.port()==0{return Err(invalid("invalid device name or port"));}
        if self.discoverable&&(!self.listen.is_ipv4()||!self.listen.ip().is_unspecified()){return Err(invalid("visible mode requires wildcard IPv4 bind"));}
        if self.avatar_rgba.is_some()&&self.avatar_pixels().is_none(){return Err(invalid("invalid avatar data"));}
        if self.avatar_style>6||self.lan_contacts.len()>MAX_TRUST||self.lan_contacts.iter().any(|(k,v)|!key_ok(k)||!label_ok(v)){return Err(invalid("invalid local profile"));}
        if self.trusted_devices.len()>MAX_TRUST||self.trusted_devices.iter().any(|(k,v)|!key_ok(k)||!label_ok(v)){return Err(invalid("invalid trusted device list"));}
        if self.saved_endpoints.len()>MAX_TRUST||self.saved_endpoints.iter().any(|(k,a)|!self.trusted_devices.contains_key(k)||!endpoint_ok(*a)){return Err(invalid("invalid saved endpoint list"));}
        if self.presence_viewers.len()>64||self.presence_viewers.iter().any(|k|!self.trusted_devices.contains_key(k)){return Err(invalid("invalid presence viewer list"));}
        if !matches!(self.scan_seconds,10|20|60){return Err(invalid("unsupported discovery interval"));}
        if let Some(server)=&self.lan_server{server.connection()?;}
        self.remote.validate()?;
        Ok(())
    }
    pub fn load(path:&Path)->io::Result<Self>{
        let value:Self=read(path)?.unwrap_or_default();value.validate()?;Ok(value)
    }
    pub fn save(&self,path:&Path)->io::Result<()>{self.validate()?;write(path,self)}
    /// Only add a peer whose key was manually verified in the current process.
    pub fn remember_verified(&mut self,manager:&crate::manager::Manager,id:u64,label:String)->io::Result<()>{
        let key=manager.verified_peer(id)?;
        if !label_ok(&label){return Err(invalid("invalid trusted device label"));}
        if self.trusted_devices.len()>=MAX_TRUST&&!self.trusted_devices.contains_key(&key){return Err(invalid("trusted device list full"));}
        self.trusted_devices.insert(key,label);Ok(())
    }
    pub fn rename_remembered(&mut self,key:&str,label:String)->io::Result<()>{
        if !label_ok(&label){return Err(invalid("invalid remembered device label"));}
        let existing=self.trusted_devices.get_mut(key).ok_or_else(||invalid("remembered device not found"))?;
        *existing=label;Ok(())
    }
    /// Store an explicitly selected endpoint for an already verified/remembered key.
    /// This is a routing hint, not authorization or proof of reachability.
    pub fn save_endpoint(&mut self,key:&str,address:SocketAddr)->io::Result<()>{
        if !self.trusted_devices.contains_key(key)||!endpoint_ok(address){return Err(invalid("remembered key and valid numeric endpoint required"));}
        self.saved_endpoints.insert(key.into(),address);Ok(())
    }
    pub fn remove_endpoint(&mut self,key:&str)->bool{self.saved_endpoints.remove(key).is_some()}
    pub fn set_presence_viewer(&mut self,key:&str,allow:bool)->io::Result<()>{
        if !self.trusted_devices.contains_key(key){return Err(invalid("remembered device required"));}
        if allow{
            if self.presence_viewers.len()>=64&&!self.presence_viewers.contains(key){return Err(invalid("presence viewer limit reached"));}
            self.presence_viewers.insert(key.into());
        }else{self.presence_viewers.remove(key);}
        Ok(())
    }
    pub fn forget(&mut self,key:&str)->bool{
        self.presence_viewers.remove(key);
        self.saved_endpoints.remove(key);self.trusted_devices.remove(key).is_some()
    }
}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
pub struct HistoryEntry{
    #[serde(skip)]
    pub session_id:Option<u64>,
    pub timestamp:u64,pub outgoing:bool,pub outcome:String,pub done:u64,pub total:u64,
}
#[derive(Clone,Default,Serialize,Deserialize)]
struct HistoryDocument{version:u32,entries:Vec<HistoryEntry>}
#[derive(Clone)]
pub struct History{path:PathBuf,writer:Arc<Mutex<()>>,doc:Arc<Mutex<HistoryDocument>>}
impl History{
    pub fn open(path:PathBuf)->io::Result<Self>{
        let doc:HistoryDocument=read(&path)?.unwrap_or_else(||HistoryDocument{version:1,entries:Vec::new()});
        if doc.version!=1||doc.entries.len()>MAX_HISTORY||doc.entries.iter().any(|e|e.done>e.total||!matches!(e.outcome.as_str(),"completed"|"failed"|"cancelled"|"declined")){
            return Err(invalid("invalid or unsupported history"));
        }
        Ok(Self{path,writer:Default::default(),doc:Arc::new(Mutex::new(doc))})
    }
    pub fn entries(&self)->Vec<HistoryEntry>{self.doc.lock().unwrap().entries.clone()}
    pub fn record(&self,s:&Snapshot)->io::Result<()>{
        let outcome=match s.phase{Phase::Completed=>"completed",Phase::Failed=>"failed",Phase::Cancelled=>"cancelled",Phase::Declined=>"declined",_=>return Err(invalid("job is not terminal"))};
        let _writer=self.writer.lock().unwrap();
        let mut next=self.doc.lock().unwrap().clone();
        next.entries.push(HistoryEntry{session_id:Some(s.id),timestamp:now(),outgoing:s.outgoing,outcome:outcome.into(),done:s.done.min(s.total),total:s.total});
        if next.entries.len()>MAX_HISTORY{let excess=next.entries.len()-MAX_HISTORY;next.entries.drain(..excess);}
        write(&self.path,&next)?;*self.doc.lock().unwrap()=next;Ok(())
    }
    pub fn remove(&self,entry:&HistoryEntry)->io::Result<()>{
        let _writer=self.writer.lock().unwrap();
        let mut next=self.doc.lock().unwrap().clone();
        let index=next.entries.iter().position(|e|e==entry).ok_or_else(||invalid("history item no longer present"))?;
        next.entries.remove(index);
        write(&self.path,&next)?;*self.doc.lock().unwrap()=next;Ok(())
    }
    pub fn clear(&self)->io::Result<()>{
        let _writer=self.writer.lock().unwrap();let next=HistoryDocument{version:1,entries:Vec::new()};
        write(&self.path,&next)?;*self.doc.lock().unwrap()=next;Ok(())
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn settings_roundtrip_and_invalid_version(){
        let dir=tempfile::tempdir().unwrap();let path=dir.path().join("settings.json");
        let mut s=Settings::load(&path).unwrap();assert!(!s.discoverable);assert!(!s.retain_history);assert!(!s.auto_refresh_devices);assert!(!s.sidebar_expanded);
        assert_eq!(s.scan_seconds,20);s.scan_seconds=0;assert!(s.save(&path).is_err());s.scan_seconds=60;
        s.device_name="My Desktop".into();s.dark_theme=false;s.background_on_close=true;s.native_notifications=true;s.auto_refresh_devices=true;s.sidebar_expanded=true;s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap().scan_seconds,60);assert!(Settings::load(&path).unwrap().auto_refresh_devices);assert!(Settings::load(&path).unwrap().sidebar_expanded);
        assert!(Settings::load(&path).unwrap().native_notifications);
        assert!(Settings::load(&path).unwrap().background_on_close);
        assert!(!Settings::load(&path).unwrap().dark_theme);
        assert_eq!(Settings::load(&path).unwrap().device_name,"My Desktop");
        s.hide_avatar_previews=true;s.check_updates=true;s.log_level=crate::diagnostics::Level::Trace;s.native_logging=false;s.save(&path).unwrap();
        let restored=Settings::load(&path).unwrap();
        assert!(restored.hide_avatar_previews);assert!(restored.check_updates);assert_eq!(restored.log_level,crate::diagnostics::Level::Trace);assert!(!restored.native_logging);
        let mut raw:serde_json::Value=serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        raw.as_object_mut().unwrap().remove("hide_avatar_previews");raw.as_object_mut().unwrap().remove("check_updates");raw.as_object_mut().unwrap().remove("log_level");raw.as_object_mut().unwrap().remove("native_logging");
        raw.as_object_mut().unwrap().remove("dark_theme");raw.as_object_mut().unwrap().remove("background_on_close");raw.as_object_mut().unwrap().remove("native_notifications");raw.as_object_mut().unwrap().remove("auto_refresh_devices");raw.as_object_mut().unwrap().remove("sidebar_expanded");raw["drop_on_other_pages"]=false.into();
        fs::write(&path,serde_json::to_vec(&raw).unwrap()).unwrap();assert!(!Settings::load(&path).unwrap().auto_refresh_devices);assert!(!Settings::load(&path).unwrap().sidebar_expanded);assert!(Settings::load(&path).unwrap().dark_theme);assert!(!Settings::load(&path).unwrap().background_on_close);assert!(!Settings::load(&path).unwrap().native_notifications);
        let legacy=Settings::load(&path).unwrap();assert!(!legacy.hide_avatar_previews);assert!(!legacy.check_updates);assert_eq!(legacy.log_level,crate::diagnostics::Level::Info);assert!(legacy.native_logging);
        raw["version"]=9.into();
        fs::write(&path,serde_json::to_vec(&raw).unwrap()).unwrap();assert!(Settings::load(&path).is_err());
    }
    #[test]fn remote_settings_roundtrip_and_legacy_default(){
        let dir=tempfile::tempdir().unwrap();let path=dir.path().join("settings.json");
        let mut s=Settings::default();assert!(!s.remote.enabled);
        s.remote.enabled=true;s.remote.endpoint=Some("127.0.0.1:52639".parse().unwrap());
        s.remote.server_name="localhost".into();s.remote.ca_certificate=Some(dir.path().join("ca.der"));
        s.remote.connect_on_startup=true;
        s.save(&path).unwrap();assert_eq!(Settings::load(&path).unwrap().remote,s.remote);
        let mut raw:serde_json::Value=serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        raw["remote"].as_object_mut().unwrap().remove("connect_on_startup");
        fs::write(&path,serde_json::to_vec(&raw).unwrap()).unwrap();
        let legacy=Settings::load(&path).unwrap();
        assert!(legacy.remote.enabled);assert!(!legacy.remote.connect_on_startup);
        assert!(!legacy.remote.startup_allowed());
        raw.as_object_mut().unwrap().remove("remote");
        fs::write(&path,serde_json::to_vec(&raw).unwrap()).unwrap();
        assert!(!Settings::load(&path).unwrap().remote.enabled);
    }
    #[test]fn history_redacts_and_caps(){
        let dir=tempfile::tempdir().unwrap();let path=dir.path().join("history.json");let h=History::open(path.clone()).unwrap();
        let s=Snapshot{id:7,outgoing:false,phase:Phase::Completed,verified:true,verification_code:Some("123456".into()),peer_id:Some("peer-secret".into()),description:"secret-filename".into(),done:2,total:2,result:Some("secret-text".into())};
        for _ in 0..257{h.record(&s).unwrap();}
        let raw=fs::read_to_string(&path).unwrap();
        for sensitive in ["123456","peer-secret","secret-filename","secret-text"]{assert!(!raw.contains(sensitive));}
        assert!(!raw.contains("session_id"));
        let loaded=History::open(path).unwrap();assert_eq!(loaded.entries().len(),256);
        assert!(loaded.entries().iter().all(|e|e.session_id.is_none()));
        loaded.remove(&loaded.entries()[0]).unwrap();
        assert_eq!(loaded.entries().len(),255);loaded.clear().unwrap();assert!(loaded.entries().is_empty());
    }
    #[test]fn endpoint_roundtrip_and_forget(){
        let dir=tempfile::tempdir().unwrap();let path=dir.path().join("settings.json");
        let mut s=Settings::default();let key=crate::public_id(&crate::identity());
        let address="192.0.2.4:52638".parse().unwrap();
        assert!(s.save_endpoint(&key,address).is_err());
        s.trusted_devices.insert(key.clone(),"Old label".into());
        s.rename_remembered(&key,"New label".into()).unwrap();
        assert!(s.rename_remembered(&key,"\n".into()).is_err());
        s.save_endpoint(&key,address).unwrap();s.save(&path).unwrap();
        let mut loaded=Settings::load(&path).unwrap();
        assert_eq!(loaded.saved_endpoints.get(&key),Some(&address));
        assert_eq!(loaded.trusted_devices.get(&key).unwrap(),"New label");
        assert!(loaded.forget(&key));assert!(loaded.saved_endpoints.is_empty());
        let mut orphan=s.clone();orphan.trusted_devices.clear();assert!(orphan.validate().is_err());
        let mut old:serde_json::Value=serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        old.as_object_mut().unwrap().remove("saved_endpoints");
        fs::write(&path,serde_json::to_vec(&old).unwrap()).unwrap();
        assert!(Settings::load(&path).unwrap().saved_endpoints.is_empty());
    }
    #[test]fn presence_viewers_are_explicit_and_removed_on_forget(){
        let dir=tempfile::tempdir().unwrap();let path=dir.path().join("settings.json");
        let mut s=Settings::default();let a=crate::public_id(&crate::identity());let b=crate::public_id(&crate::identity());
        assert!(s.set_presence_viewer(&a,true).is_err());
        s.trusted_devices.insert(a.clone(),"A".into());s.trusted_devices.insert(b.clone(),"B".into());
        assert!(s.presence_viewers.is_empty());
        s.set_presence_viewer(&a,true).unwrap();s.save(&path).unwrap();
        let mut loaded=Settings::load(&path).unwrap();assert!(loaded.presence_viewers.contains(&a));assert!(!loaded.presence_viewers.contains(&b));
        loaded.set_presence_viewer(&a,false).unwrap();assert!(loaded.presence_viewers.is_empty());
        loaded.set_presence_viewer(&a,true).unwrap();assert!(loaded.forget(&a));assert!(loaded.presence_viewers.is_empty());
        let mut raw:serde_json::Value=serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        raw.as_object_mut().unwrap().remove("presence_viewers");fs::write(&path,serde_json::to_vec(&raw).unwrap()).unwrap();
        assert!(Settings::load(&path).unwrap().presence_viewers.is_empty());
    }
    #[test]fn invalid_endpoints_and_keys(){
        for bad in ["0.0.0.0:1","127.0.0.1:0","224.0.0.1:123","255.255.255.255:12","[::]:42","[ff02::1]:42"]{
            assert!(!endpoint_ok(bad.parse().unwrap()));
        }
        assert!(endpoint_ok("[::1]:52638".parse().unwrap()));
        assert!(!key_ok(&"A".repeat(44)));
        assert!(key_ok(&crate::public_id(&crate::identity())));
    }
    #[test]fn unverified_job_cannot_be_remembered(){
        let manager=crate::manager::Manager::new(crate::identity(),"test".into()).unwrap();
        assert!(Settings::default().remember_verified(&manager,99,"unknown".into()).is_err());
    }
}
