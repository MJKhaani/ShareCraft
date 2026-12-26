//! Explicit opt-in remote connectivity configuration. No network I/O on load.
use serde::{Deserialize,Serialize};
use std::{io,net::SocketAddr,path::PathBuf};
#[derive(Clone,Debug,Default,Serialize,Deserialize,PartialEq,Eq)]
#[serde(default,deny_unknown_fields)]
pub struct RemoteConfig{
    pub enabled:bool,
    pub connect_on_startup:bool,
    pub relay_only:bool,
    pub advertise_presence:bool,
    pub query_presence:bool,
    pub endpoint:Option<SocketAddr>,
    pub server_name:String,
    pub ca_certificate:Option<PathBuf>,
    pub ca_fingerprint:String,
    pub stun_servers:Vec<String>,
}
fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidInput,"invalid remote connectivity configuration")}
impl RemoteConfig{
    pub fn validate(&self)->io::Result<()>{
        if (self.connect_on_startup||self.relay_only||self.advertise_presence||self.query_presence)&&!self.enabled{return Err(invalid());}
        if self.endpoint.is_some_and(|a|!crate::state::endpoint_ok(a)){return Err(invalid());}
        if self.server_name.len()>253||self.server_name.bytes().any(|b|!(b.is_ascii_alphanumeric()||b==b'.'||b==b'-'||b==b':')){return Err(invalid());}
        if self.ca_certificate.as_ref().is_some_and(|p|!p.is_absolute()||p.as_os_str().len()>4096){return Err(invalid());}
        if !self.ca_fingerprint.is_empty()&&(self.ca_fingerprint.len()!=64||!self.ca_fingerprint.bytes().all(|b|b.is_ascii_hexdigit())||self.ca_certificate.is_some()){return Err(invalid());}
        if self.stun_servers.len()>8||self.stun_servers.iter().any(|s|{
            let Some(host)=s.strip_prefix("stun:") else{return true;};
            host.is_empty()||host.len()>253||host.bytes().any(|b|!(b.is_ascii_alphanumeric()||matches!(b,b'.'|b'-'|b':'|b'['|b']')))
        }){return Err(invalid());}
        if self.enabled&&(self.endpoint.is_none()||self.server_name.is_empty()){return Err(invalid());}
        Ok(())
    }
    /// Relay-only mode requires explicit credential loading and manual connection.
    /// Whether a desktop may schedule a connection after identity unlock.
    /// Loading or validating settings never performs network I/O.
    pub fn startup_allowed(&self)->bool{self.enabled&&self.connect_on_startup&&!self.relay_only&&self.validate().is_ok()}
    /// Caller-initiated connection only, TLS mandatory. Never falls back to plaintext.
    #[cfg(feature="signaling-tls")]
    pub fn connect(&self,key:&k256::ecdsa::SigningKey)->io::Result<crate::signaling_client::Client>{
        let (name,cfg)=self.tls_settings()?;
        crate::signaling_client::Client::connect_tls(self.endpoint.ok_or_else(invalid)?,name,cfg,key)
    }
    #[cfg(feature="signaling-tls")]
    pub(crate) fn tls_settings(&self)->io::Result<(rustls::pki_types::ServerName<'static>,std::sync::Arc<rustls::ClientConfig>)>{
        use std::{fs,io::Read};
        use rustls::pki_types::{CertificateDer,ServerName};
        self.validate()?;
        if !self.enabled{return Err(io::Error::new(io::ErrorKind::PermissionDenied,"remote connectivity disabled"));}
        let address=self.endpoint.ok_or_else(invalid)?;
        let name=ServerName::try_from(self.server_name.clone()).map_err(|_|invalid())?;
        let cfg=if let Some(path)=self.ca_certificate.as_ref(){
            let meta=fs::symlink_metadata(path)?;
            if !meta.is_file()||meta.file_type().is_symlink()||meta.len()>65536{return Err(invalid());}
            let mut bytes=Vec::new();fs::File::open(path)?.take(65537).read_to_end(&mut bytes)?;
            if bytes.is_empty()||bytes.len()>65536{return Err(invalid());}
            crate::signaling_tls::client_config(vec![CertificateDer::from(bytes)])?
        }else if !self.ca_fingerprint.is_empty(){
            let ca=crate::signaling_tls::discover_ca(address,name.clone(),&self.ca_fingerprint)?;
            crate::signaling_tls::client_config(vec![ca])?
        }else{
            crate::signaling_tls::system_client_config()?
        };
        Ok((name,cfg))
    }
    /// Explicit transient TURN credentials. Never serialized or included in errors.
    /// Supports a single TURN server alongside configured STUN servers in automatic mode.
    /// Relay-only mode deliberately excludes all STUN URLs.
    #[cfg(feature="webrtc-engine")]
    pub fn ice_servers_with_turn(&self,url:&str,username:&str,password:&str)->io::Result<Vec<webrtc::ice_transport::ice_server::RTCIceServer>>{
        self.validate_ice_enabled()?;
        let mut servers=if self.relay_only{Vec::new()}else{self.stun_ice_servers()};
        let host=url.strip_prefix("turn:").or_else(||url.strip_prefix("turns:")).ok_or_else(invalid)?;
        let (address,transport)=host.split_once('?').map_or((host,None),|(a,t)|(a,Some(t)));
        if address.is_empty()||address.len()>253||address.bytes().any(|b|!(b.is_ascii_alphanumeric()||matches!(b,b'.'|b'-'|b':'|b'['|b']')))
            ||transport.is_some_and(|t|!matches!(t,"transport=udp"|"transport=tcp"))
            ||(url.starts_with("turns:")&&transport==Some("transport=udp"))
            ||username.is_empty()||username.len()>512||username.chars().any(char::is_control)
            ||password.is_empty()||password.len()>1024||password.chars().any(char::is_control)
            ||servers.len()>=8{return Err(invalid());}
        servers.push(webrtc::ice_transport::ice_server::RTCIceServer{
            urls:vec![url.to_owned()],username:username.to_owned(),credential:password.to_owned(),credential_type:webrtc::ice_transport::ice_credential_type::RTCIceCredentialType::Password
        });
        Ok(servers)
    }
    #[cfg(feature="webrtc-engine")]
    pub fn ice_servers(&self)->io::Result<Vec<webrtc::ice_transport::ice_server::RTCIceServer>>{
        self.validate_ice_enabled()?;
        if self.relay_only{return Err(io::Error::new(io::ErrorKind::InvalidInput,"relay-only mode requires TURN credentials"));}
        Ok(self.stun_ice_servers())
    }
    #[cfg(feature="webrtc-engine")]
    fn validate_ice_enabled(&self)->io::Result<()>{
        self.validate()?;
        if !self.enabled{return Err(io::Error::new(io::ErrorKind::PermissionDenied,"remote connectivity disabled"));}
        Ok(())
    }
    #[cfg(feature="webrtc-engine")]
    fn stun_ice_servers(&self)->Vec<webrtc::ice_transport::ice_server::RTCIceServer>{
        self.stun_servers.iter().map(|s|webrtc::ice_transport::ice_server::RTCIceServer{urls:vec![s.clone()],..Default::default()}).collect()
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn disabled_default_and_explicit_configuration(){
        let mut c=RemoteConfig::default();assert!(c.validate().is_ok());assert!(!c.enabled);
        c.enabled=true;assert!(c.validate().is_err());
        c.endpoint=Some("127.0.0.1:52639".parse().unwrap());c.server_name="localhost".into();
        assert!(c.validate().is_ok()); // automatic system trust
        c.ca_fingerprint="a".repeat(64);assert!(c.validate().is_ok());
        c.ca_certificate=Some(std::env::current_dir().unwrap().join("ca.der"));assert!(c.validate().is_err());
        c.ca_fingerprint.clear();
        assert!(c.validate().is_ok());
        c.stun_servers.push("stun:stun.example.org:3478".into());assert!(c.validate().is_ok());
        c.stun_servers.push("turn:user:password@example.org".into());assert!(c.validate().is_err());
    }
    #[test]fn startup_requires_explicit_opt_in_and_valid_config(){
        let mut c=RemoteConfig::default();
        assert!(!c.startup_allowed());
        c.connect_on_startup=true;assert!(c.validate().is_err());assert!(!c.startup_allowed());
        c.enabled=true;assert!(!c.startup_allowed());
        c.endpoint=Some("127.0.0.1:52639".parse().unwrap());c.server_name="localhost".into();
        assert!(c.startup_allowed());
        c.connect_on_startup=false;assert!(c.validate().is_ok());assert!(!c.startup_allowed());
    }
    #[test]fn presence_preferences_default_off_and_require_remote(){
        let mut c:RemoteConfig=serde_json::from_str("{}").unwrap();
        assert!(!c.advertise_presence&&!c.query_presence);
        c.query_presence=true;assert!(c.validate().is_err());
        c.enabled=true;c.endpoint=Some("127.0.0.1:52639".parse().unwrap());c.server_name="localhost".into();
        c.advertise_presence=true;assert!(c.validate().is_ok());
        assert_eq!(serde_json::from_str::<RemoteConfig>(&serde_json::to_string(&c).unwrap()).unwrap(),c);
    }
    #[test]fn relay_only_is_opt_in_and_requires_manual_start(){
        let mut c:RemoteConfig=serde_json::from_str("{}").unwrap();
        assert!(!c.relay_only);c.relay_only=true;assert!(c.validate().is_err());
        c.enabled=true;c.endpoint=Some("127.0.0.1:52639".parse().unwrap());c.server_name="localhost".into();c.connect_on_startup=true;
        assert!(c.validate().is_ok());assert!(!c.startup_allowed());
        let restored:RemoteConfig=serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert!(restored.relay_only);assert!(!restored.startup_allowed());
    }
    #[test]fn rejects_invalid_endpoints_and_paths(){
        let mut c=RemoteConfig::default();c.endpoint=Some("0.0.0.0:52639".parse().unwrap());assert!(c.validate().is_err());
        c.endpoint=None;c.ca_certificate=Some("relative.der".into());assert!(c.validate().is_err());
        c.ca_certificate=None;c.server_name="https://localhost".into();assert!(c.validate().is_err());
    }
    #[cfg(feature="webrtc-engine")]
    #[test]fn transient_turn_credentials_are_validated_and_not_serialized(){
        let mut c=RemoteConfig::default();
        assert!(c.ice_servers_with_turn("turn:relay.example.org:3478","user","secret").is_err());
        c.enabled=true;c.endpoint=Some("127.0.0.1:52639".parse().unwrap());c.server_name="localhost".into();
        c.stun_servers.push("stun:stun.example.org:3478".into());
        let servers=c.ice_servers_with_turn("turn:relay.example.org:3478?transport=tcp","user","secret").unwrap();
        assert_eq!(servers.len(),2);assert_eq!(servers[1].username,"user");assert_eq!(servers[1].credential,"secret");
        let serialized=serde_json::to_string(&c).unwrap();assert!(!serialized.contains("secret"));assert!(!serialized.contains("relay.example"));
        for url in ["stun:relay.example.org","turn:user:secret@relay.example.org","turns:relay.example.org?transport=udp","turn:relay.example.org?transport=other","turn:"]{
            assert!(c.ice_servers_with_turn(url,"user","secret").is_err());
        }
        assert!(c.ice_servers_with_turn("turn:relay.example.org","user","").is_err());
        c.stun_servers=vec!["stun:example.org".into();8];
        assert!(c.ice_servers_with_turn("turn:relay.example.org","user","secret").is_err());
    }
    #[cfg(feature="webrtc-engine")]
    #[test]fn relay_only_never_passes_stun_servers(){
        let mut c=RemoteConfig::default();
        c.enabled=true;c.endpoint=Some("127.0.0.1:52639".parse().unwrap());c.server_name="localhost".into();
        c.stun_servers=vec!["stun:example.org:3478".into();8];
        c.relay_only=true;
        assert_eq!(c.ice_servers().unwrap_err().kind(),io::ErrorKind::InvalidInput);
        let servers=c.ice_servers_with_turn("turn:relay.example.org:3478","user","secret").unwrap();
        assert_eq!(servers.len(),1);assert_eq!(servers[0].urls,vec!["turn:relay.example.org:3478"]);
        assert_eq!(c.stun_servers.len(),8);
        assert!(c.ice_servers_with_turn("stun:example.org","user","secret").is_err());
        c.relay_only=false;
        assert_eq!(c.ice_servers().unwrap().len(),8);
        assert!(c.ice_servers_with_turn("turn:relay.example.org","user","secret").is_err());
    }
    #[cfg(feature="signaling-tls")]
    #[test]fn disabled_connection_fails_before_network(){
        assert_eq!(RemoteConfig::default().connect(&crate::identity()).err().unwrap().kind(),io::ErrorKind::PermissionDenied);
    }
}
