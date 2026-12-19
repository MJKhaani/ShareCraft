//! Optional TLS 1.3 signaling transport with explicit trust roots.
//! System roots or explicit CA trust; pinned CA discovery never authenticates on the probe.
use crate::signaling_wire::{Wire,REQUEST_TIME};
use rustls::{ClientConfig,ClientConnection,ServerConfig,ServerConnection,StreamOwned,RootCertStore,pki_types::{CertificateDer,PrivateKeyDer,ServerName}};
use std::{io::{self,Read,Write},net::TcpStream,sync::Arc,time::Instant};
fn tls_error(e:rustls::Error)->io::Error{io::Error::new(io::ErrorKind::InvalidData,e)}
struct DeadlineSocket{socket:TcpStream,until:Instant}
impl DeadlineSocket{
    fn refresh(&mut self)->io::Result<()>{
        let left=self.until.saturating_duration_since(Instant::now());
        if left.is_zero(){return Err(io::ErrorKind::TimedOut.into());}
        self.socket.set_read_timeout(Some(left))?;self.socket.set_write_timeout(Some(left))
    }
}
impl Read for DeadlineSocket{
    fn read(&mut self,b:&mut [u8])->io::Result<usize>{self.refresh()?;self.socket.read(b)}
}
impl Write for DeadlineSocket{
    fn write(&mut self,b:&[u8])->io::Result<usize>{self.refresh()?;self.socket.write(b)}
    fn flush(&mut self)->io::Result<()>{self.refresh()?;self.socket.flush()}
}
pub fn client_config(roots:Vec<CertificateDer<'static>>)->io::Result<Arc<ClientConfig>>{
    if roots.is_empty()||roots.len()>16{return Err(io::Error::other("provide 1 to 16 trusted CA certificates"));}
    let mut store=RootCertStore::empty();
    for cert in roots{store.add(cert).map_err(tls_error)?;}
    let provider=Arc::new(rustls::crypto::ring::default_provider());
    let cfg=ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13]).map_err(tls_error)?
        .with_root_certificates(store).with_no_client_auth();
    Ok(Arc::new(cfg))
}
/// System trust anchors; the normal TLS handshake obtains the presented chain.
pub fn system_client_config()->io::Result<Arc<ClientConfig>>{
    let native=rustls_native_certs::load_native_certs();
    let mut roots=RootCertStore::empty();
    roots.add_parsable_certificates(native.certs);
    if roots.is_empty(){return Err(io::Error::other("no usable system CA certificates"));}
    let provider=Arc::new(rustls::crypto::ring::default_provider());
    Ok(Arc::new(ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13]).map_err(tls_error)?
        .with_root_certificates(roots).with_no_client_auth()))
}
pub fn ca_fingerprint(cert:&[u8])->String{
    use sha2::{Digest,Sha256};
    Sha256::digest(cert).iter().map(|b|format!("{b:02x}")).collect()
}
/// Discovery-only verifier. It can NEVER return certificate/signature success.
/// No credentials or application bytes are sent on the probe connection.
#[derive(Debug)]
struct CaProbe{
    expected:String,
    candidate:std::sync::Mutex<Option<CertificateDer<'static>>>,
}
impl rustls::client::danger::ServerCertVerifier for CaProbe{
    fn verify_server_cert(&self,_leaf:&CertificateDer<'_>,chain:&[CertificateDer<'_>],_name:&ServerName<'_>,_ocsp:&[u8],_now:rustls::pki_types::UnixTime)->Result<rustls::client::danger::ServerCertVerified,rustls::Error>{
        if chain.len()<=16&&chain.iter().all(|cert|!cert.is_empty()&&cert.len()<=65536){
            if let Some(cert)=chain.iter().find(|cert|ca_fingerprint(cert.as_ref())==self.expected){
                if let Ok(mut slot)=self.candidate.lock(){*slot=Some(CertificateDer::from(cert.as_ref().to_vec()));}
            }
        }
        Err(rustls::Error::General("certificate discovery only; handshake rejected".into()))
    }
    fn verify_tls12_signature(&self,_:&[u8],_:&CertificateDer<'_>,_:&rustls::DigitallySignedStruct)->Result<rustls::client::danger::HandshakeSignatureValid,rustls::Error>{
        Err(rustls::Error::General("discovery cannot authenticate".into()))
    }
    fn verify_tls13_signature(&self,_:&[u8],_:&CertificateDer<'_>,_:&rustls::DigitallySignedStruct)->Result<rustls::client::danger::HandshakeSignatureValid,rustls::Error>{
        Err(rustls::Error::General("discovery cannot authenticate".into()))
    }
    fn supported_verify_schemes(&self)->Vec<rustls::SignatureScheme>{
        rustls::crypto::ring::default_provider().signature_verification_algorithms.supported_schemes()
    }
}
/// Fetch a CA presented in the server chain, matching an independently trusted
/// SHA-256 fingerprint. Discard the probe, then use normal PKI verification.
pub fn discover_ca(address:std::net::SocketAddr,name:ServerName<'static>,fingerprint:&str)->io::Result<CertificateDer<'static>>{
    let expected=fingerprint.to_ascii_lowercase();
    if expected.len()!=64||!expected.bytes().all(|b|b.is_ascii_hexdigit()){return Err(io::Error::new(io::ErrorKind::InvalidInput,"expected 64 hexadecimal SHA-256 digits"));}
    let probe=Arc::new(CaProbe{expected,candidate:std::sync::Mutex::new(None)});
    let provider=Arc::new(rustls::crypto::ring::default_provider());
    let config=ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13]).map_err(tls_error)?
        .dangerous().with_custom_certificate_verifier(probe.clone()).with_no_client_auth();
    let socket=TcpStream::connect_timeout(&address,REQUEST_TIME)?;
    if connect(socket,name,Arc::new(config)).is_ok(){return Err(io::Error::other("unexpected successful discovery handshake"));}
    let candidate=probe.candidate.lock().map_err(|_|io::Error::other("certificate discovery unavailable"))?.take();
    candidate.ok_or_else(||io::Error::new(io::ErrorKind::PermissionDenied,"server did not present the configured CA fingerprint"))
}
pub fn server_config(chain:Vec<CertificateDer<'static>>,key:PrivateKeyDer<'static>)->io::Result<Arc<ServerConfig>>{
    if chain.is_empty()||chain.len()>16{return Err(io::Error::other("provide certificate chain"));}
    let provider=Arc::new(rustls::crypto::ring::default_provider());
    let cfg=ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13]).map_err(tls_error)?
        .with_no_client_auth().with_single_cert(chain,key).map_err(tls_error)?;
    Ok(Arc::new(cfg))
}
struct ClientWire(StreamOwned<ClientConnection,DeadlineSocket>);
struct ServerWire(StreamOwned<ServerConnection,DeadlineSocket>);
macro_rules! wire_impl{
    ($name:ident)=>{
        impl Read for $name{fn read(&mut self,b:&mut [u8])->io::Result<usize>{self.0.read(b)}}
        impl Write for $name{
            fn write(&mut self,b:&[u8])->io::Result<usize>{self.0.write(b)}
            fn flush(&mut self)->io::Result<()>{self.0.flush()}
        }
        impl Wire for $name{
            fn deadline(&mut self,until:Instant)->io::Result<()>{self.0.sock.until=until;self.0.sock.refresh()}
        }
    }
}
wire_impl!(ClientWire);wire_impl!(ServerWire);
pub fn connect(socket:TcpStream,name:ServerName<'static>,config:Arc<ClientConfig>)->io::Result<Box<dyn Wire+Send>>{
    socket.set_nodelay(true)?;
    let mut conn=ClientConnection::new(config,name).map_err(tls_error)?;
    let mut sock=DeadlineSocket{socket,until:Instant::now()+REQUEST_TIME};
    while conn.is_handshaking(){conn.complete_io(&mut sock)?;}
    Ok(Box::new(ClientWire(StreamOwned::new(conn,sock))))
}
pub fn accept(socket:TcpStream,config:Arc<ServerConfig>)->io::Result<Box<dyn Wire+Send>>{
    socket.set_nodelay(true)?;
    let mut conn=ServerConnection::new(config).map_err(tls_error)?;
    let mut sock=DeadlineSocket{socket,until:Instant::now()+REQUEST_TIME};
    while conn.is_handshaking(){conn.complete_io(&mut sock)?;}
    Ok(Box::new(ServerWire(StreamOwned::new(conn,sock))))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn empty_trust_rejected(){assert!(client_config(Vec::new()).is_err());}
}
