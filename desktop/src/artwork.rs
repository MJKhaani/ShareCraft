//! Embedded, full-colour illustrations. Both themes use the same transparent PNGs.
//! Paths are compile-time constants, never derived from a peer or a filename.
use gpui::{Image, ImageFormat, IntoElement, img, prelude::*, px};
use std::sync::{Arc, LazyLock};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Art {
    Ios,
    Macos,
    Windows,
    Debian,
    Ubuntu,
    Freebsd,
    Arch,
    Opensuse,
    Android,
    Mac,
    Tower,
    Laptop,
    Server,
    Phone,
    Upload,
    Download,
    Archive,
    Pdf,
    Photo,
    Video,
    Document,
}
impl Art {
    fn image(self) -> Arc<Image> {
        macro_rules! png {
            ($name:literal) => {{
                static DATA: LazyLock<Arc<Image>> = LazyLock::new(|| {
                    Arc::new(Image::from_bytes(
                        ImageFormat::Png,
                        include_bytes!(concat!("../../resources/artwork/", $name, ".png")).to_vec(),
                    ))
                });
                Arc::clone(&DATA)
            }};
        }
        match self {
            Self::Ios => png!("os/ios"),
            Self::Macos => png!("os/macos"),
            Self::Windows => png!("os/windows"),
            Self::Debian => png!("os/debian"),
            Self::Ubuntu => png!("os/ubuntu"),
            Self::Freebsd => png!("os/freebsd"),
            Self::Arch => png!("os/arch"),
            Self::Opensuse => png!("os/opensuse"),
            Self::Android => png!("os/android"),
            Self::Mac => png!("imac"),
            Self::Tower => png!("tower"),
            Self::Laptop => png!("laptop"),
            Self::Server => png!("server"),
            Self::Phone => png!("phone"),
            Self::Upload => png!("upload"),
            Self::Download => png!("download"),
            Self::Archive => png!("archive"),
            Self::Pdf => png!("pdf"),
            Self::Photo => png!("photo"),
            Self::Video => png!("video"),
            Self::Document => png!("document"),
        }
    }
    pub fn draw(self, side: f32) -> impl IntoElement {
        img(self.image()).size(px(side)).flex_none()
    }
    pub fn device(kind: &str) -> Self {
        match kind.trim().to_ascii_lowercase().as_str() {
            "ios" | "ipados" | "iphone" | "ipad" => Self::Ios,
            "android" => Self::Android,
            "windows" | "win32" | "win64" | "windows 10" | "windows 11" => Self::Windows,
            "macos" | "mac" | "darwin" | "osx" | "mac os x" => Self::Macos,
            "debian" | "debian gnu/linux" => Self::Debian,
            "ubuntu" => Self::Ubuntu,
            "freebsd" => Self::Freebsd,
            "arch" | "arch linux" | "archlinux" => Self::Arch,
            "opensuse"
            | "opensuse-leap"
            | "opensuse-tumbleweed"
            | "opensuse leap"
            | "opensuse tumbleweed" => Self::Opensuse,
            "phone" | "mobile" => Self::Phone,
            "desktop" | "pc" => Self::Tower,
            "imac" => Self::Mac,
            "nas" | "server" => Self::Server,
            _ => Self::Laptop,
        }
    }
    pub fn file(name: &str) -> Self {
        let ext = std::path::Path::new(name)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        match ext.to_ascii_lowercase().as_str() {
            "zip" | "rar" | "gz" | "tar" | "7z" | "tgz" | "bz2" | "xz" | "zst" => Self::Archive,
            "pdf" => Self::Pdf,
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "avif" | "heic" | "bmp" | "tiff" => {
                Self::Photo
            }
            "mov" | "mp4" | "m4v" | "webm" | "avi" | "mkv" => Self::Video,
            _ => Self::Document,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::Art::*;
    #[test]
    fn embedded_illustrations_are_transparent_and_distinct() {
        let mut ids = std::collections::HashSet::new();
        for art in [
            Ios, Macos, Windows, Debian, Ubuntu, Freebsd, Arch, Opensuse, Android, Mac, Tower,
            Laptop, Server, Phone, Upload, Download, Archive, Pdf, Photo, Video, Document,
        ] {
            let data = art.image();
            assert!(ids.insert(data.id()));
            let img = image::load_from_memory(&data.bytes).unwrap().into_rgba8();
            assert_eq!(img.width(), img.height());
            assert_eq!(img.get_pixel(0, 0)[3], 0);
            assert!(img.pixels().any(|p| p[3] > 245));
        }
    }
    #[test]
    fn artwork_routing() {
        use super::Art;
        for (label, expected) in [
            ("iOS", Ios),
            ("Windows", Windows),
            ("Debian", Debian),
            ("Ubuntu", Ubuntu),
            ("FreeBSD", Freebsd),
            ("Arch Linux", Arch),
            ("openSUSE", Opensuse),
            ("Android", Android),
            ("linux", Laptop),
        ] {
            assert_eq!(Art::device(label), expected);
        }
        assert_eq!(Art::device("macOS"), Macos);
        assert_eq!(Art::file("report.PDF"), Pdf);
        assert_eq!(Art::file("nested/photo.webp"), Photo);
        assert_eq!(Art::file("invoice.pdf.exe"), Document);
    }
}
