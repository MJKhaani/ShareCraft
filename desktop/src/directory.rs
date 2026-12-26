//! Single-flight directory updates. No networking on the UI thread.
use super::Runtime;
use sharecraft::{discovery::Peer, lan_directory::heartbeat_once, lan_server::LanServer};
use std::{
    io,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

type ResultSet = io::Result<(Duration, Vec<Peer>)>;
#[derive(Default)]
pub struct DirectoryClient {
    current: Option<LanServer>,
    pending: Option<mpsc::Receiver<ResultSet>>,
    next: Option<Instant>,
    pub status: String,
}
impl Runtime {
    pub fn poll_directory(&mut self, now: Instant) -> Option<(Duration, Vec<Peer>)> {
        let running = self.receiver_running() && self.settings.discoverable;
        let target = self
            .settings
            .lan_server
            .as_ref()
            .filter(|c| c.enabled && running);
        let state = &mut self.directory;
        if state.current.as_ref() != target {
            state.current = target.cloned();
            state.next = None;
            state.status.clear();
            // Discard any in-flight answer from the previous server.
            state.pending = None;
        }
        let config = target?;
        if let Some(rx) = &state.pending {
            let result = match rx.try_recv() {
                Ok(v) => v,
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(_) => Err(io::Error::other("Directory worker stopped")),
            };
            state.pending = None;
            match result {
                Ok((interval, peers)) => {
                    state.next = Some(now + interval);
                    state.status = format!("Connected · {} other devices", peers.len());
                    return Some((interval, peers));
                }
                Err(e) => {
                    state.status = format!("Connection failed ({:?}) · retrying in 10s", e.kind());
                    state.next = Some(now + Duration::from_secs(10));
                    return None;
                }
            }
        }
        if state.next.is_some_and(|t| now < t) {
            return None;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let key = self.key.clone();
        let name = self.settings.device_name.clone();
        let port = self.listen.port();
        let avatar = self
            .picture
            .shared
            .lock()
            .ok()
            .and_then(|p| p.as_ref().map(|v| v.checksum.clone()));
        let config = config.clone();
        state.pending = Some(rx);
        if state.status.is_empty() {
            state.status = "Connecting…".into()
        }
        let _ = thread::Builder::new()
            .name("lan-directory".into())
            .spawn(move || {
                let _ = tx.send(heartbeat_once(&config, &key, &name, port, avatar));
            });
        None
    }
}
