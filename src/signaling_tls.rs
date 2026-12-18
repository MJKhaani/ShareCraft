//! Optional TLS 1.3 signaling transport with explicit trust roots.
//! No insecure verification mode, system trust fallback or automatic discovery.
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
