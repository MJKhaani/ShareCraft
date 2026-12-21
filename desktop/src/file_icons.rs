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

struct Directory;
impl Asset for Directory {
    type Source = PathBuf;
    type Output = bool;
    fn load(path: PathBuf, _: &mut App) -> impl Future<Output = bool> + Send + 'static {
        async move { path.is_dir() }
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
    type Output = Option<Arc<Image>>;
    fn load(kind: Kind, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        async move { kind.lookup().map(Arc::new) }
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
        if let Some(path) = self.local.as_ref() {
            match window.use_asset::<Directory>(path, cx) {
                Some(true) => self.kind = Kind::Folder,
                None => {
                    return gpui::div()
                        .size(px(self.side))
                        .flex_none()
                        .into_any_element();
                }
                _ => {}
            }
        }
        touch(&self.kind, cx);
        match window.use_asset::<Native>(&self.kind, cx) {
            Some(Some(icon)) => img(icon).size(px(self.side)).flex_none().into_any_element(),
            Some(None) => self.kind.fallback().draw(self.side).into_any_element(),
            None => gpui::div()
                .size(px(self.side))
                .flex_none()
                .into_any_element(),
        }
    }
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
