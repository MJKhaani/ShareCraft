//! One signed heartbeat per TLS connection. No transfer or signaling grants.
use crate::{
    discovery::Peer,
    invalid,
    signaling_wire::{read_frame, write_frame, Wire, REQUEST_TIME},
    Discovery,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use k256::ecdsa::{
    signature::{Signer, Verifier},
    Signature, SigningKey, VerifyingKey,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    io,
    net::{Ipv4Addr, SocketAddr, TcpStream},
    sync::Mutex,
    time::{Duration, Instant},
};

const LIMIT: usize = 256;
fn bad() -> io::Error {
    invalid("invalid LAN directory registration or policy")
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub listen: SocketAddr,
    allowed_networks: Vec<String>,
    #[serde(default = "heartbeat")]
    heartbeat_interval: u64,
    #[serde(default = "expiry")]
    device_timeout: u64,
}
fn heartbeat() -> u64 {
    10
}
fn expiry() -> u64 {
    30
}

pub struct Directory {
    networks: Vec<(u32, u32)>,
    interval: u64,
    lifetime: Duration,
    entries: Mutex<HashMap<String, (Instant, Entry)>>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    ip: Ipv4Addr,
    packet: Discovery,
}
#[derive(Serialize, Deserialize)]
struct Snapshot {
    interval: u64,
    entries: Vec<Entry>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Registration {
    packet: Discovery,
    signature: String,
}

fn validate(p: &Discovery) -> io::Result<()> {
    let info = &p.device_info;
    let label =
        |s: &str, n| !s.trim().is_empty() && s.len() <= n && !s.chars().any(char::is_control);
    if p.request
        || !p.valid_peer()
        || p.supported_versions != ["v2"]
        || !label(&info.name, 256)
        || !label(&info.kind, 24)
        || info.os.as_ref().is_some_and(|s| !label(s, 32))
        || info
            .sharecraft_avatar_v1
            .as_ref()
            .is_some_and(|s| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
        || serde_json::to_vec(p)?.len() > 800
    {
        return Err(bad());
    }
    Ok(())
}
fn challenge(nonce: &[u8; 32], p: &Discovery) -> io::Result<Vec<u8>> {
    let mut bytes = b"ShareCraft LAN directory v1\0".to_vec();
    bytes.extend_from_slice(nonce);
    serde_json::to_writer(&mut bytes, p)?;
    Ok(bytes)
}
impl Directory {
    pub fn new(p: Policy) -> io::Result<Self> {
        if !matches!(p.listen.ip(),std::net::IpAddr::V4(ip) if ip.is_private())
            || p.listen.port() == 0
            || !(1..=128).contains(&p.allowed_networks.len())
            || !(5..=60).contains(&p.heartbeat_interval)
            || !(2 * p.heartbeat_interval..=300).contains(&p.device_timeout)
        {
            return Err(bad());
        }
        let mut networks = Vec::new();
        for spec in p.allowed_networks {
            let (base, prefix) = spec.split_once('/').ok_or_else(bad)?;
            let ip = base.parse::<Ipv4Addr>().map_err(|_| bad())?;
            let bits = prefix.parse::<u32>().map_err(|_| bad())?;
            if !(1..=32).contains(&bits) {
                return Err(bad());
            }
            let mask = u32::MAX << (32 - bits);
            let start = u32::from(ip);
            if start & mask != start
                || !ip.is_private()
                || !Ipv4Addr::from(start | !mask).is_private()
            {
                return Err(bad());
            }
            networks.push((start, mask));
        }
        Ok(Self {
            networks,
            interval: p.heartbeat_interval,
            lifetime: Duration::from_secs(p.device_timeout),
            entries: Mutex::new(HashMap::new()),
        })
    }
    pub fn permits(&self, ip: Ipv4Addr) -> bool {
        self.networks
            .iter()
            .any(|&(base, mask)| u32::from(ip) & mask == base)
    }
    fn register(
        &self,
        ip: Ipv4Addr,
        nonce: &[u8; 32],
        r: Registration,
        now: Instant,
    ) -> io::Result<Snapshot> {
        if !self.permits(ip) {
            return Err(bad());
        }
        let p = r.packet;
        validate(&p)?;
        let key = VerifyingKey::from_sec1_bytes(&crate::decode::<33>(&p.public_key)?)
            .map_err(|_| bad())?;
        let sig = Signature::from_slice(&crate::decode::<64>(&r.signature)?).map_err(|_| bad())?;
        key.verify(&challenge(nonce, &p)?, &sig)
            .map_err(|_| bad())?;
        let mut all = self.entries.lock().map_err(|_| bad())?;
        all.retain(|_, (until, _)| *until > now);
        let id = p.public_key.clone();
        if all.len() >= LIMIT && !all.contains_key(&id) {
            return Err(bad());
        }
        all.insert(id.clone(), (now + self.lifetime, Entry { ip, packet: p }));
        Ok(Snapshot {
            interval: self.interval,
            entries: all
                .iter()
                .filter(|(k, _)| **k != id)
                .map(|(_, (_, e))| e.clone())
                .collect(),
        })
    }
    pub fn serve(&self, mut wire: impl Wire, ip: Ipv4Addr) -> io::Result<()> {
        use rand_core::{OsRng, RngCore};
        if !self.permits(ip) {
            return Err(bad());
        }
        let mut nonce = [0u8; 32];
        OsRng.fill_bytes(&mut nonce);
        write_frame(&mut wire, &nonce)?;
        let r = read_frame(&mut wire, Instant::now() + REQUEST_TIME)?;
        let snapshot = self.register(ip, &nonce, r, Instant::now())?;
        write_frame(&mut wire, &snapshot)
    }
}
fn signed(key: &SigningKey, nonce: &[u8; 32], packet: Discovery) -> io::Result<Registration> {
    validate(&packet)?;
    let sig: Signature = key
        .try_sign(&challenge(nonce, &packet)?)
        .map_err(|_| bad())?;
    Ok(Registration {
        packet,
        signature: STANDARD.encode(sig.to_bytes()),
    })
}

pub fn heartbeat_once(
    config: &crate::lan_server::LanServer,
    key: &SigningKey,
    name: &str,
    port: u16,
    avatar: Option<String>,
) -> io::Result<(Duration, Vec<Peer>)> {
    let remote = config.connection()?;
    let (server, tls) = remote.tls_settings()?;
    let socket = TcpStream::connect_timeout(&config.endpoint, REQUEST_TIME)?;
    let wire = crate::signaling_tls::connect(socket, server, tls)?;
    exchange(wire, key, name, port, avatar)
}
fn exchange(
    mut wire: impl Wire,
    key: &SigningKey,
    name: &str,
    port: u16,
    avatar: Option<String>,
) -> io::Result<(Duration, Vec<Peer>)> {
    let nonce = read_frame(&mut wire, Instant::now() + REQUEST_TIME)?;
    let mut packet = crate::discovery::packet(key, name, port, true);
    packet.device_info.sharecraft_avatar_v1 = avatar;
    write_frame(&mut wire, &signed(key, &nonce, packet)?)?;
    let snapshot: Snapshot = read_frame(&mut wire, Instant::now() + REQUEST_TIME)?;
    if !(5..=60).contains(&snapshot.interval) || snapshot.entries.len() > LIMIT {
        return Err(bad());
    }
    let mut cache = crate::discovery::PeerCache::default();
    let own = crate::public_id(key);
    for e in snapshot.entries {
        if !e.ip.is_private() {
            return Err(bad());
        }
        validate(&e.packet)?;
        cache.observe(
            e.packet,
            SocketAddr::new(e.ip.into(), 0),
            &own,
            Instant::now(),
        );
    }
    Ok((Duration::from_secs(snapshot.interval), cache.into_peers()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{discovery::packet, identity};
    fn directory() -> Directory {
        Directory::new(serde_json::from_str(r#"{"listen":"192.168.1.20:52639","allowed_networks":["192.168.4.0/24","192.168.5.0/24"]}"#).unwrap()).unwrap()
    }
    #[test]
    fn private_networks_only() {
        let d = directory();
        assert!(d.permits("192.168.4.1".parse().unwrap()));
        assert!(!d.permits("192.168.6.1".parse().unwrap()));
        for invalid in [
            "0.0.0.0/0",
            "10.0.0.0/7",
            "192.168.1.1/24",
            "8.8.8.8/32",
            "10.0.0.0/33",
        ] {
            let p = Policy {
                listen: "192.168.1.20:52639".parse().unwrap(),
                allowed_networks: vec![invalid.into()],
                heartbeat_interval: 10,
                device_timeout: 30,
            };
            assert!(Directory::new(p).is_err());
        }
    }
    #[test]
    fn reject_replay_forgery_and_expired_devices() {
        let d = directory();
        let a = identity();
        let b = identity();
        let now = Instant::now();
        let ip = "192.168.4.1".parse().unwrap();
        let reg = || signed(&a, &[1; 32], packet(&a, "A", 52638, true)).unwrap();
        assert!(d.register(ip, &[2; 32], reg(), now).is_err());
        assert!(d
            .register(
                ip,
                &[1; 32],
                signed(&b, &[1; 32], packet(&a, "fake", 1, true)).unwrap(),
                now
            )
            .is_err());
        assert!(d
            .register("192.168.6.1".parse().unwrap(), &[1; 32], reg(), now)
            .is_err());
        assert!(d
            .register(ip, &[1; 32], reg(), now)
            .unwrap()
            .entries
            .is_empty());
        let other = || signed(&b, &[3; 32], packet(&b, "B", 52638, true)).unwrap();
        let peers = d
            .register(ip, &[3; 32], other(), now + Duration::from_secs(29))
            .unwrap();
        assert_eq!(peers.entries.len(), 1);
        assert!(d
            .register(ip, &[3; 32], other(), now + Duration::from_secs(30))
            .unwrap()
            .entries
            .is_empty());
    }
    #[cfg(feature = "signaling-tls-tests")]
    #[test]
    fn tls_clients_discover_across_vlans() {
        use crate::signaling_tls::{accept, client_config, connect, server_config};
        use rcgen::{CertificateParams, KeyPair};
        use rustls::pki_types::PrivatePkcs8KeyDer;
        use std::net::TcpListener;
        let secret = KeyPair::generate().unwrap();
        let cert = CertificateParams::new(vec!["localhost".into()])
            .unwrap()
            .self_signed(&secret)
            .unwrap();
        let server = server_config(
            vec![cert.der().clone()],
            PrivatePkcs8KeyDer::from(secret.serialize_der()).into(),
        )
        .unwrap();
        let client = client_config(vec![cert.der().clone()]).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            let dir = directory();
            for ip in ["192.168.4.11", "192.168.5.12", "192.168.4.11"] {
                let (socket, _) = listener.accept().unwrap();
                dir.serve(accept(socket, server.clone()).unwrap(), ip.parse().unwrap())
                    .unwrap();
            }
        });
        let beat = |k, name, port| {
            let wire = connect(
                TcpStream::connect(addr).unwrap(),
                "localhost".try_into().unwrap(),
                client.clone(),
            )
            .unwrap();
            exchange(wire, k, name, port, Some("a".repeat(64)))
                .unwrap()
                .1
        };
        let a = identity();
        let b = identity();
        assert!(beat(&a, "A", 52638).is_empty());
        let found = beat(&b, "B", 41000);
        assert_eq!(found[0].address.to_string(), "192.168.4.11:52638");
        assert_eq!(found[0].packet.public_key, crate::public_id(&a));
        let updated = beat(&a, "A", 52638);
        assert_eq!(updated[0].address.to_string(), "192.168.5.12:41000");
        assert_eq!(
            updated[0].packet.device_info.sharecraft_avatar_v1,
            Some("a".repeat(64))
        );
        worker.join().unwrap();
    }
}
