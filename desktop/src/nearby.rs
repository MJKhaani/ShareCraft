use super::*;

impl Desktop {
    pub(super) fn refresh(&mut self) {
        if self.scan.is_some() {
            return;
        }
        self.next_scan = Instant::now() + Duration::from_secs(self.rt.settings.scan_seconds);
        diagnostics::record(Event::DiscoveryStarted);
        let key = self.rt.key.clone();
        let advertisement = self.rt.scan_advertisement();
        let (tx, rx) = mpsc::sync_channel(1);
        match thread::Builder::new()
            .name("desktop-discovery".into())
            .spawn(move || {
                let _ = tx.send(discovery::scan_desktop(
                    &key,
                    Duration::from_secs(5),
                    advertisement,
                ));
            }) {
            Ok(_) => {
                self.scan = Some(rx);
            }
            Err(e) => self.notice = format!("Discovery worker failed: {}", e.kind()),
        }
    }
    fn merge_discovered(&mut self, p: discovery::Peer, now: Instant, lifetime: Option<Duration>) {
        // Give a scheduled five-second scan time to finish before expiring scan-only peers.
        let interval = if self.auto_scan {
            self.rt.settings.scan_seconds
        } else {
            0
        };
        let expires = Some(now + lifetime.unwrap_or_else(|| Duration::from_secs(20.max(interval + 6))));
        let peer = Peer {
            checksum: p
                .packet
                .device_info
                .sharecraft_avatar_v1
                .filter(|s| peer_photo::valid(s)),
            expires,
            key: p.packet.public_key,
            name: p.packet.device_info.name,
            kind: p
                .packet
                .device_info
                .os
                .filter(|os| Art::device(os) != Art::Laptop)
                .unwrap_or(p.packet.device_info.kind),
            address: p.address,
            manual: false,
        };
        if let Some(old) = self.peers.iter_mut().find(|old| old.key == peer.key) {
            if !old.manual {
                *old = peer;
            }
        } else if self.peers.len() < 256 {
            self.peers.push(peer);
        }
    }
    pub(super) fn expire_devices(&mut self, now: Instant) {
        self.peers
            .retain(|p| p.manual || p.expires.is_some_and(|until| until > now));
    }
    pub(super) fn poll_scan(&mut self) {
        let now = Instant::now();
        self.expire_devices(now);
        if let Some((interval, found)) = self.rt.poll_directory(now) {
            for peer in found {
                self.merge_discovered(peer, now, Some(interval * 2 + Duration::from_secs(2)));
            }
        }
        for p in self.rt.take_observed() {
            self.merge_discovered(p, now, None);
        }
        let Some(receiver) = self.scan.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(found)) => {
                diagnostics::record(Event::PeersFound(found.len()));
                for p in found {
                    self.merge_discovered(p, now, None);
                }
                self.scan = None;
                diagnostics::record(Event::DiscoveryFinished);
            }
            Ok(Err(e)) => {
                self.notice = format!("Discovery failed: {e}");
                self.scan = None;
                diagnostics::failure(diagnostics::Operation::Discovery, &e);
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.notice = "Discovery worker exited".into();
                self.scan = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    pub(super) fn selected_peer(&self) -> Option<Peer> {
        self.peers
            .iter()
            .find(|p| Some(&p.key) == self.selected.as_ref())
            .cloned()
    }
}
