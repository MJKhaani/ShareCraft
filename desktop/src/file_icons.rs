//! Resolve file types off the UI thread. Only locally selected paths may be stat'ed.
//! Incoming names never reach a filesystem or shell API.
use crate::artwork::Art;
use gpui::{App, Asset, Image, IntoElement, RenderOnce, Window, img, prelude::*, px};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
mod windows;
#[cfg(not(any(windows, target_os = "macos")))]
mod xdg;

#[derive(Clone, Hash, PartialEq, Eq, Debug)]
enum Kind {
    Folder,
    File(String),
}
impl Kind {
    fn file(path: &Path) -> Self {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .filter(|s| {
                s.len() <= 32
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'_'))
            })
            .unwrap_or_default();
        Self::File(ext.to_ascii_lowercase())
    }
    fn fallback(&self) -> Art {
        match self {
            Self::Folder => Art::Download,
            Self::File(ext) => Art::file(&format!("item.{ext}")),
        }
    }
    fn lookup(&self) -> Option<Image> {
        #[cfg(windows)]
        {
            windows::lookup(self)
        }
        #[cfg(target_os = "macos")]
        {
            mac::lookup(self)
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            xdg::lookup(self)
        }
    }
}

struct LocalInfo;
impl Asset for LocalInfo {
    type Source = PathBuf;
    type Output = Option<(bool, u64)>;
    fn load(path: PathBuf, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        async move {
            std::fs::symlink_metadata(path)
                .ok()
                .map(|m| (m.is_dir(), m.len()))
        }
    }
}
// Peer-supplied extensions can be arbitrarily varied over a long session.
#[derive(Default)]
struct RecentTypes(std::collections::VecDeque<Kind>);
impl gpui::Global for RecentTypes {}
fn touch(kind: &Kind, cx: &mut App) {
    let keys = &mut cx.default_global::<RecentTypes>().0;
    if let Some(pos) = keys.iter().position(|k| k == kind) {
        keys.remove(pos);
    }
    keys.push_back(kind.clone());
    if keys.len() > 128 {
        let expired = keys.pop_front().unwrap();
        cx.remove_asset::<Native>(&expired);
    }
}
struct Native;
impl Asset for Native {
    type Source = Kind;
    type Output = Option<Arc<gpui::RenderImage>>;
    fn load(kind: Kind, cx: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        let renderer = cx.svg_renderer();
        async move { kind.lookup()?.to_image_data(renderer).ok() }
    }
}
#[derive(IntoElement)]
pub(super) struct FileIcon {
    local: Option<PathBuf>,
    kind: Kind,
    side: f32,
}
impl RenderOnce for FileIcon {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Start native lookup in parallel with metadata. A resident type
        // illustration covers cold starts, including unmounted local volumes.
        let info = self
            .local
            .as_ref()
            .map(|p| window.use_asset::<LocalInfo>(p, cx));
        if matches!(info, Some(Some(Some((true, _))))) {
            self.kind = Kind::Folder;
        }
        touch(&self.kind, cx);
        let image = window
            .use_asset::<Native>(&self.kind, cx)
            .flatten()
            .unwrap_or_else(|| self.kind.fallback().instant(cx));
        img(image).size(px(self.side)).flex_none()
    }
}
pub(super) fn warm(window: &mut Window, cx: &mut App) {
    let _ = window.use_asset::<Native>(&Kind::Folder, cx);
    for ext in ["pdf", "png", "jpg", "txt", "zip", "docx"] {
        let _ = window.use_asset::<Native>(&Kind::File(ext.into()), cx);
    }
}
pub(super) fn description(path: &Path, window: &mut Window, cx: &mut App) -> String {
    match window.use_asset::<LocalInfo>(&path.to_owned(), cx) {
        Some(Some((true, _))) => "Folder".into(),
        Some(Some((false, n))) => crate::rates::bytes(n),
        Some(None) => "Unavailable".into(),
        None => "Checking size…".into(),
    }
}
pub(super) fn invalidate(path: &Path, cx: &mut App) {
    cx.remove_asset::<LocalInfo>(&path.to_owned());
}
pub(super) fn local(path: &Path, side: f32) -> FileIcon {
    FileIcon {
        local: Some(path.to_owned()),
        kind: Kind::file(path),
        side,
    }
}
pub(super) fn incoming(name: &str, side: f32) -> FileIcon {
    FileIcon {
        local: None,
        kind: Kind::file(Path::new(name)),
        side,
    }
}
pub(super) fn folder(side: f32) -> FileIcon {
    FileIcon {
        local: None,
        kind: Kind::Folder,
        side,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remote_names_only_supply_safe_extensions() {
        let icon = incoming("folder/REPORT.PDF", 40.);
        assert!(icon.local.is_none());
        assert_eq!(icon.kind, Kind::File("pdf".into()));
        for name in ["evil.txt:other", "bad.abc\0def", "x.a\\s", "noext"] {
            assert_eq!(incoming(name, 32.).kind, Kind::File(String::new()));
        }
    }
}
