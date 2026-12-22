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
    pub fn instant(self, cx: &gpui::App) -> Arc<gpui::RenderImage> {
        // The fallback set is finite and each illustration is decoded at most once.
        static CACHE: LazyLock<
            std::sync::Mutex<std::collections::HashMap<u64, Arc<gpui::RenderImage>>>,
        > = LazyLock::new(Default::default);
        let image = self.image();
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        cache
            .entry(image.id())
            .or_insert_with(|| {
                image
                    .to_image_data(cx.svg_renderer())
                    .expect("tested embedded artwork")
            })
            .clone()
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
    fn machine(badge: Self) -> Self {
        match badge {
            Self::Macos => Self::Mac,
            Self::Windows => Self::Tower,
            Self::Freebsd => Self::Server,
            Self::Ios | Self::Android => Self::Phone,
            Self::Arch | Self::Opensuse | Self::Debian | Self::Ubuntu => Self::Laptop,
            _ => badge,
        }
    }
    pub fn hardware(kind: &str, photo: Option<Arc<gpui::RenderImage>>) -> impl IntoElement {
        let badge = Self::device(kind);
        let hardware = Self::machine(badge);
        let show_badge = photo.is_some() || hardware != badge;
        gpui::div()
            .relative()
            .size(px(46.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .when(photo.is_none(), |row| row.child(hardware.draw(46.)))
            .when_some(photo, |row, image| {
                row.child(
                    img(image)
                        .size(px(40.))
                        .rounded(px(10.))
                        .debug_selector(|| "peer-photo".into()),
                )
            })
            .when(show_badge, |row| {
                row.child(
                    gpui::div()
                        .absolute()
                        .bottom_0()
                        .right_0()
                        .child(badge.draw(17.)),
                )
            })
    }
    pub fn platform_label(kind: &str) -> String {
        match Self::device(kind) {
            Self::Macos => "macOS",
            Self::Windows => "Windows",
            Self::Freebsd => "FreeBSD",
            Self::Ios => "iOS",
            Self::Android => "Android",
            Self::Arch => "Arch Linux",
            Self::Opensuse => "openSUSE",
            Self::Debian => "Debian",
            Self::Ubuntu => "Ubuntu",
            _ if kind.eq_ignore_ascii_case("linux") => "Linux",
            _ => {
                return kind
                    .chars()
                    .filter(|ch| !ch.is_control())
                    .take(30)
                    .collect();
            }
        }
        .into()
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
#[derive(Clone)]
pub struct PeerPreview {
    badge: Art,
    photo: Option<Arc<gpui::RenderImage>>,
    label: String,
    colors: super::Colors,
}
impl PeerPreview {
    pub fn new(
        kind: &str,
        photo: Option<Arc<gpui::RenderImage>>,
        label: String,
        colors: super::Colors,
    ) -> Self {
        Self {
            badge: Art::device(kind),
            photo,
            label,
            colors,
        }
    }
}
impl gpui::Render for PeerPreview {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let c = self.colors;
        let image = match &self.photo {
            Some(photo) => img(photo.clone())
                .size(px(144.))
                .rounded(px(20.))
                .into_any_element(),
            None => Art::machine(self.badge).draw(144.).into_any_element(),
        };
        gpui::div()
            .debug_selector(|| "peer-preview".into())
            .w(px(188.))
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .p_3()
            .rounded_xl()
            .shadow_lg()
            .border_1()
            .border_color(gpui::rgb(c.border))
            .bg(gpui::rgb(c.panel))
            .text_color(gpui::rgb(c.text))
            .child(image)
            .child(
                gpui::div()
                    .w_full()
                    .truncate()
                    .text_center()
                    .text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(self.label.clone()),
            )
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
