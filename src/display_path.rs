//! UI text only. Keep the original OS path for every filesystem operation.
use std::path::Path;

pub fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    #[cfg(windows)]
    return windows_label(&text);
    #[cfg(not(windows))]
    text.into_owned()
}

#[cfg(any(windows, test))]
fn windows_label(text: &str) -> String {
    if let Some(tail) = text.strip_prefix(r"\\?\") {
        if tail
            .get(..4)
            .is_some_and(|s| s.eq_ignore_ascii_case(r"UNC\"))
        {
            return format!(r"\\{}", &tail[4..]);
        }
        if matches!(tail.as_bytes(), [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic()) {
            return tail.to_owned();
        }
    }
    text.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_drive_and_share_labels() {
        assert_eq!(
            windows_label(r"\\?\C:\Users\Me\Downloads"),
            r"C:\Users\Me\Downloads"
        );
        assert_eq!(
            windows_label(r"\\?\UNC\server\share\文"),
            r"\\server\share\文"
        );
        for path in [
            r"\\?\Volume{abc}\",
            r"\\.\pipe\test",
            r"\\host\share",
            r"C:\",
            r"\\?\文",
        ] {
            assert_eq!(windows_label(path), path);
        }
    }
}
