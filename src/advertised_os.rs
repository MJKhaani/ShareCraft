//! Optional desktop artwork hint. Never advertise versions, host details or arbitrary os-release data.
pub(crate) fn hint() -> Option<&'static str> {
    static OS: std::sync::OnceLock<Option<&'static str>> = std::sync::OnceLock::new();
    *OS.get_or_init(|| match std::env::consts::OS {
        "linux" => ["/etc/os-release", "/usr/lib/os-release"]
            .iter()
            .find_map(|path| std::fs::read_to_string(path).ok())
            .and_then(|s| distribution(&s)),
        "freebsd" => Some("freebsd"),
        "android" => Some("android"),
        "ios" => Some("ios"),
        _ => None,
    })
}
fn distribution(release: &str) -> Option<&'static str> {
    let id = release
        .lines()
        .find_map(|line| line.trim().strip_prefix("ID="))?
        .trim_matches(['"', '\'']);
    match id {
        "debian" => Some("debian"),
        "ubuntu" => Some("ubuntu"),
        "arch" => Some("arch"),
        "opensuse" | "opensuse-leap" | "opensuse-tumbleweed" | "opensuse-slowroll" => {
            Some("opensuse")
        }
        _ => None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_ids_are_advertised() {
        for id in ["arch", "debian", "ubuntu", "opensuse"] {
            assert_eq!(
                distribution(&format!("VERSION_ID=12\nID=\"{id}\"")),
                Some(id)
            );
        }
        assert_eq!(distribution("ID=opensuse-tumbleweed"), Some("opensuse"));
        assert_eq!(distribution("ID_LIKE=debian\nID=private"), None);
    }
}
