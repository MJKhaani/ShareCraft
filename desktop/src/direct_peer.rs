//! Direct entry validation: no DNS lookup, probing, or implicit connection.
use std::{io,net::SocketAddr};
use sharecraft::state::{endpoint_ok,key_ok};
pub fn parse(text:&str,own:&str)->io::Result<(SocketAddr,String)>{
    if text.len()>512{return Err(io::Error::other("Direct peer entry exceeds 512 bytes."));}
    let mut parts=text.split_whitespace();
    let address=parts.next().and_then(|p|p.parse::<SocketAddr>().ok()).filter(|a|endpoint_ok(*a))
        .ok_or_else(||io::Error::other("Enter a numeric unicast IP:PORT (IPv6 in brackets)."))?;
    let key=parts.next().filter(|k|key_ok(k)&&*k!=own)
        .ok_or_else(||io::Error::other("Enter a valid peer public key other than your own."))?;
    if parts.next().is_some(){return Err(io::Error::other("Expected IP:PORT PUBLIC_KEY only."));}
    Ok((address,key.to_owned()))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn canonical_key_and_address(){
        let own=sharecraft::public_id(&sharecraft::identity());let key=sharecraft::public_id(&sharecraft::identity());
        assert_eq!(parse(&format!("[::1]:52638 {key}"),&own).unwrap().1,key);
        for value in [format!("0.0.0.0:42 {key}"),format!("host:42 {key}"),format!("127.0.0.1:42 {own}"),format!("127.0.0.1:42 {}", "A".repeat(44)),format!("127.0.0.1:42 {key} extra")]{
            assert!(parse(&value,&own).is_err());
        }
    }
}
