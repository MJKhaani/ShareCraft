//! Saved directory endpoint. Separate from WebRTC and its allowlist.
use crate::remote_config::RemoteConfig;
use serde::{Deserialize, Serialize};
use std::{
    io,
    net::{IpAddr, SocketAddr},
};
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LanServer {
    pub enabled: bool,
    pub endpoint: SocketAddr,
    pub server_name: String,
    #[serde(default)]
    pub ca_fingerprint: String,
}
impl LanServer {
    pub fn parse(s: &str) -> io::Result<Self> {
        let fields: Vec<_> = s.split_whitespace().collect();
        if !(2..=3).contains(&fields.len()) {
            return Err(crate::invalid("Expected IP:port TLS-name [CA-SHA256]"));
        }
        let config = Self {
            enabled: false,
            endpoint: fields[0]
                .parse()
                .map_err(|_| crate::invalid("Invalid server address"))?,
            server_name: fields[1].into(),
            ca_fingerprint: fields.get(2).unwrap_or(&"").to_string(),
        };
        config.connection()?;
        Ok(config)
    }
    pub fn connection(&self) -> io::Result<RemoteConfig> {
        if !matches!(self.endpoint.ip(),IpAddr::V4(ip) if ip.is_private()) {
            return Err(crate::invalid("Use a private IPv4 address"));
        }
        let config = RemoteConfig {
            enabled: true,
            endpoint: Some(self.endpoint),
            server_name: self.server_name.clone(),
            ca_fingerprint: self.ca_fingerprint.clone(),
            ..Default::default()
        };
        config.validate()?;
        Ok(config)
    }
}
