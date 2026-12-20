//! TURN credential payload, independent of GPUI. No plaintext settings storage.
use std::io;
use sharecraft::{remote_config::RemoteConfig,webrtc_engine::IceServer};
use zeroize::Zeroizing;

pub struct TurnSecret(Zeroizing<Vec<u8>>);
fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidInput,"invalid TURN credential")}
impl TurnSecret{
    pub fn from_input(url:&str,user:&str,password:&[u8],config:&RemoteConfig)->io::Result<Self>{
        let password=std::str::from_utf8(password).map_err(|_|invalid())?;
        // Validate before allocating a serialized copy.
        drop(config.ice_servers_with_turn(url,user,password)?);
        let bytes=Zeroizing::new(serde_json::to_vec(&[url,user,password]).map_err(|_|invalid())?);
        Self::decode(bytes,config)
    }
    pub fn from_environment(config:&RemoteConfig)->io::Result<Option<Self>>{
        let read=|name:&str|match std::env::var(name){
            Ok(value)=>Ok(Some(Zeroizing::new(value))),
            Err(std::env::VarError::NotPresent)=>Ok(None),
            Err(_)=>Err(invalid()),
        };
        match (read("SHARECRAFT_TURN_URL")?,read("SHARECRAFT_TURN_USERNAME")?,read("SHARECRAFT_TURN_PASSWORD")?){
            (None,None,None)=>Ok(None),
            (Some(url),Some(user),Some(password))=>{
                Self::from_input(&url,&user,password.as_bytes(),config).map(Some)
            }
            _=>Err(invalid()),
        }
    }
    pub fn decode(bytes:Zeroizing<Vec<u8>>,config:&RemoteConfig)->io::Result<Self>{
        if bytes.is_empty()||bytes.len()>12288{return Err(invalid());}
        let secret=Self(bytes);
        drop(secret.ice(config)?);
        Ok(secret)
    }
    pub fn bytes(&self)->&[u8]{&self.0}
    pub fn ice(&self,config:&RemoteConfig)->io::Result<Vec<IceServer>>{
        let [url,user,password]:[String;3]=serde_json::from_slice(&self.0).map_err(|_|invalid())?;
        let url=Zeroizing::new(url);let user=Zeroizing::new(user);let password=Zeroizing::new(password);
        config.ice_servers_with_turn(&url,&user,&password)
    }
}
pub fn slot(public_id:&str)->String{
    use sha2::{Digest,Sha256};
    let digest=Sha256::digest(public_id.as_bytes());
    format!("https://sharecraft.local/turn/{digest:x}")
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn credential_scope_and_validation(){
        assert_ne!(slot("identity-a"),slot("identity-b"));
        assert_eq!(slot("identity-a"),slot("identity-a"));
        let mut c=RemoteConfig::default();
        c.enabled=true;c.endpoint=Some("127.0.0.1:52639".parse().unwrap());c.server_name="localhost".into();
        let secret=TurnSecret::decode(Zeroizing::new(br#"["turn:relay.example.org:3478","user","secret"]"#.to_vec()),&c).unwrap();
        assert_eq!(secret.ice(&c).unwrap()[0].credential,"secret");
        assert!(TurnSecret::decode(Zeroizing::new(b"invalid".to_vec()),&c).is_err());
        let entered=TurnSecret::from_input("turn:relay.example.org:3478","user",b"secret",&c).unwrap();
        assert_eq!(entered.ice(&c).unwrap()[0].credential,"secret");
        assert!(TurnSecret::from_input("turn:relay.example.org","user",b"",&c).is_err());
        assert!(TurnSecret::from_input("turn:relay.example.org","user",b"\xff",&c).is_err());
        assert!(!serde_json::to_string(&c).unwrap().contains("secret"));
    }
}
