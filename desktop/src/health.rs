//! Local, user-initiated checks. The only TCP connection is to loopback.
use sharecraft::diagnostics::{self, Operation};
use std::{
    io::{self, Write},
    net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket},
    path::Path,
    time::Duration,
};

fn writable(dir: &Path) -> io::Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(b"ShareCraft")?;
    file.as_file().sync_all()?;
    file.close()
}
fn multicast() -> io::Result<()> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.set_broadcast(true)?;
    let group = sharecraft::GROUP.parse().map_err(io::Error::other)?;
    socket.join_multicast_v4(&group, &Ipv4Addr::UNSPECIFIED)
}
fn loopback() -> io::Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let _client = TcpStream::connect_timeout(&listener.local_addr()?, Duration::from_secs(2))?;
    listener.accept().map(|_| ())
}
pub fn run(root: &Path, settings: &Path) -> Vec<String> {
    let mut lines = vec!["Pass · Desktop window and graphics initialized".into()];
    let mut check = |operation, label: &str, result: io::Result<()>, hint: &str| {
        lines.push(match result {
            Ok(()) => format!("Pass · {label}"),
            Err(e) => {
                diagnostics::failure(operation, &e);
                format!("Failed · {label} ({}) · {hint}", e.kind())
            }
        })
    };
    check(
        Operation::Listener,
        "TCP loopback",
        loopback(),
        "Check local network permissions.",
    );
    check(
        Operation::Discovery,
        "UDP broadcast and multicast join",
        multicast(),
        "Check the active network interface and multicast permissions.",
    );
    check(
        Operation::FileCheck,
        "Receive folder",
        writable(root),
        "Choose a writable folder in Transfers.",
    );
    check(
        Operation::SaveSettings,
        "Settings folder",
        settings
            .parent()
            .ok_or(io::ErrorKind::InvalidInput.into())
            .and_then(writable),
        "Check configuration folder permissions.",
    );
    check(
        Operation::LogDirectory,
        "Log folder",
        diagnostics::directory().and_then(|path| {
            std::fs::create_dir_all(&path)?;
            writable(&path)
        }),
        "Check SHARECRAFT_LOG_DIR and available space.",
    );
    check(
        Operation::LoadSettings,
        "Saved configuration",
        settings
            .metadata()
            .and_then(|_| sharecraft::state::Settings::load(settings).map(|_| ())),
        "Review the saved settings file and permissions.",
    );
    check(
        Operation::Instance,
        "Single-instance handoff",
        sharecraft::state::config_root().and_then(|dir| crate::instance::probe(&dir)),
        "Check access to the private instance folder and local loopback.",
    );
    lines
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn probe_cleans_up_and_does_not_create_missing_receive_folders() {
        let dir = tempfile::tempdir().unwrap();
        writable(dir.path()).unwrap();
        assert!(writable(&dir.path().join("missing")).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
