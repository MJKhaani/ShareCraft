//! Shared GPUI controls. Event handlers and secret buffers belong to the caller.
use super::{avatar, theme::Colors};
use gpui::{
    App, ClickEvent, Div, FocusHandle, IntoElement, SharedString, Window, div, prelude::*, px, rgb,
};
use std::sync::{Arc, LazyLock};

// Native-sized rasters avoid sampling the 1254px packaging image in a
// 32px box. Decode each scale once and keep the transparent edges.
#[derive(IntoElement)]
struct Brand;
impl gpui::RenderOnce for Brand {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        macro_rules! raster {
            ($file:literal) => {{
                static LOGO: LazyLock<Arc<gpui::Image>> = LazyLock::new(|| {
                    Arc::new(gpui::Image::from_bytes(
                        gpui::ImageFormat::Png,
                        include_bytes!(concat!("../../resources/brand/", $file)).to_vec(),
                    ))
                });
                Arc::clone(&LOGO)
            }};
        }
        let scale = window.scale_factor();
        let logo = if scale <= 1. {
            raster!("logo-32.png")
        } else if scale <= 2. {
            raster!("logo-64.png")
        } else {
            raster!("logo-96.png")
        };

        gpui::img(logo).size(px(32.)).flex_none().rounded(px(8.))
    }
}
pub fn logo() -> impl IntoElement {
    Brand
}

#[derive(Clone, Copy)]
pub enum Icon {
    Power,
    Error,
    Warning,
    Bug,
    Pulse,

    ExpandSidebar,
    CollapseSidebar,
    Sliders,
    Down,
    Up,
    More,

    Person,
    Camera,
    Plus,
    Close,
    Trash,
    Copy,
    Info,
    Grid,
    Clock,
    Send,
    Lock,
    Inbox,
    Palette,
    Save,
    Shield,
    OpenFolder,
    Next,
    Previous,

    Sun,
    Moon,
    Monitor,
    Phone,
    Edit,
    Refresh,
    Network,
    Receive,
    Document,
    Check,
    Laptop,
    Transfers,
    History,
    Settings,
    Upload,
    Download,
    Folder,
    Key,
    Bell,
    Search,
}
impl Icon {
    fn path(self) -> &'static str {
        match self {
            Self::Power => "M12 2V11M6 5A9 9 0 1 0 18 5",
            Self::Error => "M22 12A10 10 0 1 1 2 12A10 10 0 1 1 22 12M9 9L15 15M9 15L15 9",
            Self::Warning => "M10.3 4Q12 1 13.7 4L22 18Q23 21 20 21H4Q1 21 2 18ZM12 9V13M12 17V17.2",
            Self::Bug => "M7 11Q7 6 12 6Q17 6 17 11V16A5 5 0 0 1 7 16ZM9 6L7 3M15 6L17 3M7 11H17M12 11V21M7 10L3 7M17 10L21 7M7 14H3M17 14H21M7 17L3 20M17 17L21 20",
            Self::Pulse => "M2 12H7L10 4L14 20L17 12H22",
            Self::ExpandSidebar => {
                "M4 4H20Q22 4 22 6V18Q22 20 20 20H4Q2 20 2 18V6Q2 4 4 4ZM9 4V20M14 9L17 12L14 15"
            }
            Self::CollapseSidebar => {
                "M4 4H20Q22 4 22 6V18Q22 20 20 20H4Q2 20 2 18V6Q2 4 4 4ZM9 4V20M17 9L14 12L17 15"
            }
            Self::Sliders => {
                "M3 7H8M12 7H21M3 17H14M18 17H21M12 7A2 2 0 1 1 8 7A2 2 0 1 1 12 7M18 17A2 2 0 1 1 14 17A2 2 0 1 1 18 17"
            }
            Self::Down => "M5 9L12 16L19 9",
            Self::Up => "M5 15L12 8L19 15",
            Self::More => "M5 12H5.2M12 12H12.2M19 12H19.2",
            Self::Person => "M16 7A4 4 0 1 1 8 7A4 4 0 1 1 16 7ZM4 21V19Q4 14 12 14T20 19V21",
            Self::Camera => {
                "M3 6H7L9 3H15L17 6H21Q22 6 22 8V18Q22 20 20 20H4Q2 20 2 18V8Q2 6 3 6ZM16 13A4 4 0 1 1 8 13A4 4 0 1 1 16 13Z"
            }
            Self::Plus => "M5 12H19M12 5V19",
            Self::Close => "M6 6L18 18M6 18L18 6",
            Self::Trash => "M3 6H21M9 6V3H15V6M5 6L6 21H18L19 6M10 10V17M14 10V17",
            Self::Copy => "M8 8H21V21H8ZM4 16H3V3H15V4",
            Self::Info => "M22 12A10 10 0 1 1 2 12A10 10 0 1 1 22 12ZM12 11V17M12 7H12.1",
            Self::Grid => "M3 3H10V10H3ZM14 3H21V10H14ZM3 14H10V21H3ZM14 14H21V21H14Z",
            Self::Clock => "M22 12A10 10 0 1 1 2 12A10 10 0 1 1 22 12ZM12 6V12L16 14",
            Self::Send => "M3 10L21 3L14 21L11 13ZM11 13L21 3",
            Self::Lock => "M5 10H19V21H5ZM8 10V7A4 4 0 0 1 16 7V10M12 14V17",
            Self::Inbox => "M2 13L6 4H18L22 13V20H2ZM2 13H8L10 16H14L16 13H22",
            Self::Palette => {
                "M12 2C6 2 2 6 2 12S6 22 12 22C16 22 12 17 16 16H18C25 16 22 2 12 2ZM7 12H7.2M9 7H9.2M14 6H14.2M18 10H18.2"
            }
            Self::Save => "M4 3H16L21 8V21H3V3ZM8 3V9H16V3M8 21V14H16V21",
            Self::Shield => "M12 2L21 6V11Q21 18 12 22Q3 18 3 11V6ZM8 12L11 15L16 9",
            Self::OpenFolder => "M3 20L2 5H9L12 8H20V11M3 20H19L22 11H6Z",
            Self::Next => "M4 12H20M14 6L20 12L14 18",
            Self::Previous => "M20 12H4M10 6L4 12L10 18",
            Self::Sun => {
                "M16 12A4 4 0 1 1 8 12A4 4 0 1 1 16 12ZM12 1V4M12 20V23M1 12H4M20 12H23M4 4L6 6M18 18L20 20M4 20L6 18M18 6L20 4"
            }
            Self::Moon => "M21 14A9.5 9.5 0 1 1 10 3A8.5 8.5 0 0 0 21 14Z",
            Self::Check => "M4 12L10 18L20 6",
            Self::Document => "M5 3H14L19 8V21H5ZM14 3V8H19M8 12H16M8 16H14",
            Self::Receive => {
                "M2 7Q2 4 5 4H9L12 7H19Q22 7 22 10V17Q22 20 19 20H5Q2 20 2 17ZM12 10V17M9 14L12 17L15 14"
            }
            Self::Network => "M2 8Q12 -1 22 8M5 12Q12 5 19 12M8 16Q12 12 16 16M12 20H12.1",
            Self::Refresh => {
                "M20 4V10H14M4 20V14H10M20 10A8.2 8.2 0 0 0 5 8M4 14A8.2 8.2 0 0 0 19 16"
            }
            Self::Edit => "M4 16L16 4Q18 2 20 4Q22 6 20 8L8 20L3 21ZM14 6L18 10",
            Self::Phone => "M8 2H16Q18 2 18 4V20Q18 22 16 22H8Q6 22 6 20V4Q6 2 8 2ZM11 19H13",
            Self::Monitor => {
                "M4 3H20Q22 3 22 5V15Q22 17 20 17H4Q2 17 2 15V5Q2 3 4 3ZM12 17V21M8 21H16"
            }
            Self::Laptop => {
                "M4 16V6Q4 4 6 4H18Q20 4 20 6V16M4 16H20L22 19Q22 20 21 20H3Q2 20 2 19Z"
            }
            Self::Transfers => "M7 17V3M3 7L7 3L11 7M17 7V21M13 17L17 21L21 17",
            Self::History => "M3 5V10H8M3.4 10A9 9 0 1 1 4 16M12 7V12L16 14",
            Self::Settings => {
                "M10 2H14L15 5L17 6L20 5L22 9L20 11V13L22 15L20 19L17 18L15 19L14 22H10L9 19L7 18L4 19L2 15L4 13V11L2 9L4 5L7 6L9 5ZM15.5 12A3.5 3.5 0 1 1 8.5 12A3.5 3.5 0 1 1 15.5 12Z"
            }
            Self::Upload => "M12 16V3M7 8L12 3L17 8M4 15V18Q4 21 7 21H17Q20 21 20 18V15",
            Self::Download => "M12 3V16M7 11L12 16L17 11M4 15V18Q4 21 7 21H17Q20 21 20 18V15",
            Self::Folder => {
                "M2 7Q2 4 5 4H9L12 7H19Q22 7 22 10V17Q22 20 19 20H5Q2 20 2 17ZM12 17V10M9 13L12 10L15 13"
            }
            Self::Key => "M14 14A6 6 0 1 0 10 10L3 17V21H7V18H10V16ZM16 7H16.2",
            Self::Bell => "M5 11A7 7 0 1 1 19 11Q19 15 21 17H3Q5 15 5 11ZM9 20Q12 24 15 20",
            Self::Search => "M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10M15 15L21 21",
        }
    }
    pub fn draw(self, ink: u32, side: f32) -> impl IntoElement {
        gpui::svg()
            .path(self.name())
            .size(px(side))
            .flex_none()
            .text_color(rgb(ink))
    }
    fn name(self) -> &'static str {
        match self {
            Self::Power => "power.svg",
            Self::Error => "error.svg",
            Self::Warning => "warning.svg",
            Self::Bug => "bug.svg",
            Self::Pulse => "pulse.svg",
            Self::ExpandSidebar => "expand-sidebar.svg",
            Self::CollapseSidebar => "collapse-sidebar.svg",
            Self::Sliders => "sliders.svg",
            Self::Down => "down.svg",
            Self::Up => "up.svg",
            Self::More => "more.svg",
            Self::Person => "person.svg",
            Self::Camera => "camera.svg",
            Self::Plus => "plus.svg",
            Self::Close => "close.svg",
            Self::Trash => "trash.svg",
            Self::Copy => "copy.svg",
            Self::Info => "info.svg",
            Self::Grid => "grid.svg",
            Self::Clock => "clock.svg",
            Self::Send => "send.svg",
            Self::Lock => "lock.svg",
            Self::Inbox => "inbox.svg",
            Self::Palette => "palette.svg",
            Self::Save => "save.svg",
            Self::Shield => "shield.svg",
            Self::OpenFolder => "openfolder.svg",
            Self::Next => "next.svg",
            Self::Previous => "previous.svg",
            Self::Laptop => "laptop.svg",
            Self::Transfers => "transfers.svg",
            Self::History => "history.svg",
            Self::Settings => "settings.svg",
            Self::Upload => "upload.svg",
            Self::Download => "download.svg",
            Self::Folder => "folder.svg",
            Self::Key => "key.svg",
            Self::Bell => "bell.svg",
            Self::Sun => "sun.svg",
            Self::Moon => "moon.svg",
            Self::Check => "check.svg",
            Self::Document => "document.svg",
            Self::Receive => "receive.svg",
            Self::Network => "network.svg",
            Self::Refresh => "refresh.svg",
            Self::Edit => "edit.svg",
            Self::Phone => "phone.svg",
            Self::Monitor => "monitor.svg",
            Self::Search => "search.svg",
        }
    }
}

// GPUI caches the monochrome mask at the requested pixel size. Tint is applied at paint.
pub struct Icons;
const ICONS: [Icon; 49] = [
    Icon::Power,
    Icon::Error,
    Icon::Warning,
    Icon::Bug,
    Icon::Pulse,

    Icon::ExpandSidebar,
    Icon::CollapseSidebar,
    Icon::Sliders,
    Icon::Down,
    Icon::Up,
    Icon::More,
    Icon::Person,
    Icon::Camera,
    Icon::Plus,
    Icon::Close,
    Icon::Trash,
    Icon::Copy,
    Icon::Info,
    Icon::Grid,
    Icon::Clock,
    Icon::Send,
    Icon::Lock,
    Icon::Inbox,
    Icon::Palette,
    Icon::Save,
    Icon::Shield,
    Icon::OpenFolder,
    Icon::Next,
    Icon::Previous,
    Icon::Sun,
    Icon::Moon,
    Icon::Check,
    Icon::Document,
    Icon::Receive,
    Icon::Network,
    Icon::Refresh,
    Icon::Edit,
    Icon::Phone,
    Icon::Monitor,
    Icon::Laptop,
    Icon::Transfers,
    Icon::History,
    Icon::Settings,
    Icon::Upload,
    Icon::Download,
    Icon::Folder,
    Icon::Key,
    Icon::Bell,
    Icon::Search,
];
impl gpui::AssetSource for Icons {
    fn load(&self, path: &str) -> gpui::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        Ok(ICONS.iter().find(|icon|icon.name()==path).map(|icon|{
            let svg=format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="{}" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" fill="none"/></svg>"#,icon.path());
            std::borrow::Cow::Owned(svg.into_bytes())
        }))
    }
    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|icon| icon.name().starts_with(path))
            .map(|icon| icon.name().into())
            .collect())
    }
}

/// Stable control IDs keep icon selection independent of display text and counts.
fn action_icon(id: &str) -> Option<Icon> {
    use Icon::*;
    Some(match id {
        "setting-section-Profile" | "account-photo" | "setup-account" | "avatar-cycle" => Person,
        "setting-section-Transfers" | "live-transfers" | "transfer-filter-Active" => Transfers,
        "setting-section-System" | "open-startup-apps" | "open-login-items" => Monitor,
        "setting-section-Network" | "remote-connect" => Network,
        "setting-section-Diagnostics" => Sliders,
        "setting-section-About" => Info,
        "about-source" => Document,
        "check-update" | "install-update" => Refresh,
        "download-update" => Download,
        "about-site" => Network,
        "avatar-photo" => Camera,
        "avatar-reset" | "transfer-filter-All" => Grid,
        "transfer-filter-Needs review" | "toggle-inbox" | "review-incoming" => Inbox,
        "transfer-filter-Queued" | "queue-staged" | "queue-draft" => Clock,
        "transfer-filter-Finished" | "check-unlock" | "check-staged" | "assign-drop" => Check,
        "scan" | "share-inbox-refresh" | "network-rescan" | "integration-refresh" | "recovery" => {
            Refresh
        }
        "toggle-direct" | "network-manual" | "add-direct" => Plus,
        "close-direct" | "clear-recipient" | "clear-search" | "dismiss-notice" | "cancel-all"
        | "clear-staged" | "clear-draft" => Close,
        "folders" | "root" | "setup-dir" | "remote-ca-picker" => OpenFolder,
        "files" | "setup-review" => Document,
        "save-endpoint" => Save,
        "enroll-unlock" | "save-unlock" | "unlock-keychain" | "turn-save" => Key,
        "setup-start" => Lock,
        "test-notification" => Bell,
        "notification-settings" | "history-settings" => Settings,
        "view-history" => History,
        "send-draft" | "send-staged" | "remote-send-files" | "remote-send-text" => Send,
        "manual" | "clipboard" | "integration-copy" => Copy,
        "setup-back" | "previous-staged" | "history-prev" | "previous-batch" => Previous,
        "setup-next" | "next-staged" | "history-next" | "next-batch" => Next,
        "remove-unlock-credential"
        | "forget-keychain"
        | "clear-history"
        | "queue-clear"
        | "turn-remove" => Trash,
        "rename-remembered" => Edit,
        _ if id.starts_with("copy-") => Copy,
        _ if id.starts_with("reveal-") => OpenFolder,
        _ if id.starts_with("accept-") || id.starts_with("verify-") => Check,
        _ if id.starts_with("decline-") || id.starts_with("cancel-") => Close,
        _ if id.starts_with("remove-") || id.starts_with("queue-remove-") => Trash,
        _ => return None,
    })
}
pub fn icon_button(
    id: impl Into<SharedString>,
    icon: Icon,
    c: Colors,
    outlined: bool,
    click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .flex_none()
        .size(px(36.))
        .flex()
        .justify_center()
        .items_center()
        .rounded_md()
        .when(outlined, |row| row.border_1().border_color(rgb(c.border)))
        .cursor_pointer()
        .hover(move |row| row.bg(rgb(c.raised)))
        .child(icon.draw(c.text, 18.))
        .on_click(click)
}
pub fn link(
    id: &'static str,
    label: &'static str,
    c: Colors,
    click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor_pointer()
        .text_sm()
        .text_color(rgb(c.focus))
        .underline()
        .child(label)
        .on_click(click)
}
pub fn section(icon: Icon, label: &'static str, c: Colors) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(icon.draw(c.focus, 20.))
        .child(title(label))
}
pub fn button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    c: Colors,
    primary: bool,
    click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let id = id.into();
    div().flex().items_center().child(
        div()
            .id(id.clone())
            .when(
                id.as_ref() == "setup-next" || id.as_ref() == "setup-start",
                |d| d.min_w(px(158.)),
            )
            .debug_selector(|| format!("btn-{id}"))
            .flex()
            .items_center()
            .justify_center()
            .px_3()
            .py(px(6.))
            .rounded_md()
            .cursor_pointer()
            .border_1()
            .border_color(rgb(if primary { c.accent } else { c.border }))
            .bg(rgb(if primary { c.accent } else { c.panel }))
            .text_color(rgb(if primary { c.on_accent } else { c.text }))
            .text_sm()
            .font_weight(gpui::FontWeight::MEDIUM)
            .hover(move |d| {
                d.border_color(rgb(c.focus))
                    .bg(rgb(if primary { c.accent } else { c.raised }))
                    .text_color(rgb(if primary { c.on_accent } else { c.text }))
            })
            .gap_2()
            .when_some(
                action_icon(&id).filter(|_| id.as_ref() != "setup-next"),
                |row, icon| row.child(icon.draw(if primary { c.on_accent } else { c.text }, 16.)),
            )
            .child(label.into())
            .when(id.as_ref() == "setup-next", |row| {
                row.child(Icon::Next.draw(c.on_accent, 16.))
            })
            .on_click(click),
    )
}
pub fn segment(
    id: &'static str,
    icon: Icon,
    label: impl Into<SharedString>,
    c: Colors,
    active: bool,
    click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let ink = if active { c.focus } else { c.text };
    div()
        .id(id)
        .debug_selector(move || id.into())
        .flex()
        .flex_1()
        .justify_center()
        .items_center()
        .gap_2()
        .py(px(5.))
        .px_3()
        .cursor_pointer()
        .rounded_md()
        .bg(rgb(if active { c.raised } else { c.panel }))
        .text_color(rgb(ink))
        .hover(move |d| d.bg(rgb(c.raised)))
        .child(icon.draw(ink, 18.))
        .child(label.into())
        .on_click(click)
}
pub fn segments(c: Colors) -> Div {
    div()
        .flex()
        .rounded_md()
        .border_1()
        .border_color(rgb(c.border))
        .bg(rgb(c.panel))
        .p(px(2.))
}
pub fn page_heading(label: &'static str) -> Div {
    div()
        .text_size(px(29.))
        .font_weight(gpui::FontWeight::BOLD)
        .child(label)
}
pub fn status_dot(c: Colors) -> Div {
    div()
        .size(px(8.))
        .rounded_full()
        .flex_none()
        .bg(rgb(c.online))
}
pub fn empty(
    art: crate::artwork::Art,
    label: &'static str,
    detail: &'static str,
    c: Colors,
) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .py_10()
        .child(art.draw(108.))
        .child(title(label))
        .child(subtitle(detail, c))
}
pub fn tab(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    c: Colors,
    active: bool,
    click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let id = id.into();
    div()
        .id(id.clone())
        .flex()
        .items_center()
        .gap_2()
        .when_some(action_icon(&id), |row, icon| {
            row.child(icon.draw(if active { c.focus } else { c.text }, 16.))
        })
        .px_3()
        .py_2()
        .cursor_pointer()
        .border_b_2()
        .border_color(rgb(if active { c.focus } else { c.bg }))
        .font_weight(if active {
            gpui::FontWeight::SEMIBOLD
        } else {
            gpui::FontWeight::NORMAL
        })
        .text_color(rgb(if active { c.focus } else { c.text }))
        .hover(move |d| d.bg(rgb(c.raised)))
        .child(label.into())
        .on_click(click)
}
struct SidebarTip(&'static str, Colors);
impl gpui::Render for SidebarTip {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .text_sm()
            .rounded_md()
            .border_1()
            .border_color(rgb(self.1.border))
            .bg(rgb(self.1.panel))
            .text_color(rgb(self.1.text))
            .child(self.0)
    }
}
pub fn sidebar_toggle(
    expanded: bool,
    c: Colors,
    click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (icon, label) = if expanded {
        (Icon::CollapseSidebar, "Collapse sidebar")
    } else {
        (Icon::ExpandSidebar, "Expand sidebar")
    };
    div()
        .id("toggle-sidebar")
        .debug_selector(|| "toggle-sidebar".into())
        .size(px(44.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .cursor_pointer()
        .hover(move |d| d.bg(rgb(c.raised)))
        .tooltip(move |_, cx| cx.new(|_| SidebarTip(label, c)).into())
        .child(icon.draw(c.text, 21.))
        .on_click(click)
}
pub fn navigation(
    label: &'static str,
    icon: Icon,
    c: Colors,
    active: bool,
    count: usize,
    expanded: bool,
    click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let ink = if active { c.focus } else { c.text };
    div()
        .id(label)
        .debug_selector(move || label.into())
        .flex_none()
        .relative()
        .flex()
        .items_center()
        .h(px(44.))
        .gap_3()
        .rounded_md()
        .cursor_pointer()
        .bg(rgb(if active { c.raised } else { c.rail }))
        .text_color(rgb(ink))
        .hover(move |d| d.bg(rgb(c.raised)))
        .when(expanded, |d| d.px_3())
        .when(!expanded, |d| {
            d.justify_center()
                .tooltip(move |_, cx| cx.new(|_| SidebarTip(label, c)).into())
        })
        .child(icon.draw(ink, 20.))
        .when(expanded, |d| d.child(label).child(div().flex_1()))
        .when(count > 0, |d| {
            d.child(
                div()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(expanded, |b| b.px_2().text_sm())
                    .when(!expanded, |b| {
                        b.absolute()
                            .right_0()
                            .top_0()
                            .min_w(px(17.))
                            .h(px(17.))
                            .px(px(3.))
                            .text_size(px(11.))
                    })
                    .bg(rgb(c.accent))
                    .text_color(rgb(c.on_accent))
                    .child(if !expanded && count > 99 {
                        "99+".to_owned()
                    } else {
                        count.to_string()
                    }),
            )
        })
        .on_click(click)
}
pub fn switch(
    id: impl Into<SharedString>,
    label: &'static str,
    c: Colors,
    on: bool,
    click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let id=id.into();
    div()
        .id(id.clone())
        .debug_selector(move||format!("switch-{id}"))
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .px_2()
        .py_2()
        .cursor_pointer()
        .rounded_md()
        .hover(move |d| d.bg(rgb(c.raised)))
        .child(label)
        .child(
            div()
                .flex()
                .flex_none()
                .w(px(40.))
                .p(px(3.))
                .rounded_full()
                .bg(rgb(if on { c.accent } else { c.muted }))
                .when(on, |d| d.justify_end())
                .child(div().size(px(16.)).rounded_full().bg(rgb(if on {
                    c.on_accent
                } else {
                    c.panel
                }))),
        )
        .on_click(click)
}
pub fn progress(c: Colors, value: f32) -> Div {
    div()
        .h(px(7.))
        .w_full()
        .rounded_full()
        .bg(rgb(c.raised))
        .child(
            div()
                .h_full()
                .w(gpui::relative(value.clamp(0., 1.)))
                .rounded_full()
                .bg(rgb(c.accent)),
        )
}
pub fn panel(c: Colors) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(rgb(c.border))
        .bg(rgb(c.panel))
}
pub fn heading(icon: Icon, label: &'static str, c: Colors) -> Div {
    div()
        .flex()
        .gap_2()
        .items_center()
        .child(icon.draw(c.focus, 20.))
        .child(label)
}
pub fn title(s: impl Into<SharedString>) -> Div {
    div()
        .text_xl()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(s.into())
}
pub fn subtitle(s: impl Into<SharedString>, c: Colors) -> Div {
    div().text_sm().text_color(rgb(c.muted)).child(s.into())
}

pub fn device_avatar(key: &str, c: Colors) -> Div {
    let (cells, color) = avatar::pattern(key);
    let mut image = div()
        .flex_none()
        .flex()
        .flex_col()
        .p_1()
        .rounded_lg()
        .bg(rgb(c.raised));
    for row in cells.chunks_exact(5) {
        let mut line = div().flex();
        for &on in row {
            line = line.child(div().size(px(6.)).rounded_full().bg(rgb(if on {
                c.avatars[color]
            } else {
                c.raised
            })));
        }
        image = image.child(line);
    }
    image
}

#[derive(Clone, Copy)]
pub struct Input {
    pub colors: Colors,
    pub focused: bool,
    pub empty: bool,
    pub placeholder: &'static str,
    pub error: Option<&'static str>,
}
impl Input {
    pub fn frame(self, id: impl Into<gpui::ElementId>, focus: &FocusHandle) -> gpui::Stateful<Div> {
        let c = self.colors;
        div()
            .id(id)
            .track_focus(focus)
            .relative()
            .cursor_text()
            .px_3()
            .py_2()
            .rounded_md()
            .border_1()
            .border_color(rgb(if self.error.is_some() {
                c.error
            } else if self.focused {
                c.focus
            } else {
                c.border
            }))
            .bg(rgb(c.panel))
            .text_color(rgb(if self.empty && !self.focused {
                c.muted
            } else {
                c.text
            }))
    }
    pub fn secret(self, masked: String) -> String {
        let value = if self.empty { String::new() } else { masked };
        if self.focused {
            format!("{value}│")
        } else if self.empty {
            self.placeholder.into()
        } else {
            value
        }
    }
    pub fn wrap(self, control: impl IntoElement) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .min_w_0()
            .child(control)
            .when_some(self.error, |d, msg| {
                d.child(
                    div()
                        .text_sm()
                        .text_color(rgb(self.colors.error))
                        .child(msg),
                )
            })
    }
}
pub fn profile_error(listen: bool, text: &str) -> Option<&'static str> {
    let text = text.trim();
    if listen {
        if !text
            .parse::<std::net::SocketAddr>()
            .is_ok_and(|addr| addr.port() != 0)
        {
            return Some("Enter a numeric IP and port from 1 to 65535.");
        }
    } else if text.is_empty() || text.len() > 256 || text.chars().any(char::is_control) {
        return Some("Enter a device name of up to 256 bytes.");
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scaled_brand_assets_keep_alpha() {
        for (side, png) in [
            (32, &include_bytes!("../../resources/brand/logo-32.png")[..]),
            (64, &include_bytes!("../../resources/brand/logo-64.png")[..]),
            (96, &include_bytes!("../../resources/brand/logo-96.png")[..]),
        ] {
            let logo = image::load_from_memory(png).unwrap().into_rgba8();
            assert_eq!(logo.dimensions(), (side, side));
            assert_eq!(logo.get_pixel(side / 2, side / 2)[3], 255);
            for x in [0, side - 1] {
                for y in [0, side - 1] {
                    assert_eq!(logo.get_pixel(x, y)[3], 0);
                }
            }
        }
    }
    #[test]
    fn logo_corners_are_transparent() {
        let img = image::load_from_memory(include_bytes!("../../resources/logo.png"))
            .unwrap()
            .into_rgba8();
        for x in [0, img.width() - 1] {
            for y in [0, img.height() - 1] {
                assert_eq!(img.get_pixel(x, y)[3], 0);
            }
        }
        assert_eq!(img.get_pixel(img.width() / 2, img.height() / 2)[3], 255);
    }
    #[test]
    fn icon_names_resolve_to_unique_generated_masks() {
        use gpui::AssetSource;
        let names = Icons.list("").unwrap();
        let mut seen = std::collections::HashSet::new();
        for name in names {
            let bytes = Icons.load(&name).unwrap().unwrap();
            let svg = std::str::from_utf8(&bytes).unwrap();
            assert!(svg.contains("viewBox=\"0 0 24 24\""));
            assert!(seen.insert(bytes));
        }
        assert_eq!(seen.len(), ICONS.len());
        assert!(Icons.load("other.svg").unwrap().is_none());
    }

    #[test]
    fn secret_placeholder_is_never_part_of_the_typed_value() {
        for midnight in [false, true] {
            let mut input = Input {
                colors: Colors::new(midnight),
                focused: false,
                empty: true,
                placeholder: "Enter passphrase",
                error: None,
            };
            assert_eq!(input.secret(String::new()), "Enter passphrase");
            input.focused = true;
            assert_eq!(input.secret(String::new()), "│");
            input.empty = false;
            assert_eq!(input.secret("•••".into()), "•••│");
        }
    }

    #[test]
    fn profile_validation() {
        for address in ["", "localhost:50", "10.0.0.1", "[::]:0", "127.0.0.1:99999"] {
            assert!(profile_error(true, address).is_some());
        }
        for address in ["0.0.0.0:52638", "[::1]:123"] {
            assert_eq!(profile_error(true, address), None);
        }
        assert!(profile_error(false, "   ").is_some());
        assert_eq!(profile_error(false, "Studio Mac"), None);
    }
}

pub fn checkbox(
    id: impl Into<SharedString>,
    label: &'static str,
    c: Colors,
    on: bool,
    click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .flex()
        .items_center()
        .gap_2()
        .py_1()
        .cursor_pointer()
        .child(
            div()
                .size(px(18.))
                .rounded_sm()
                .border_1()
                .border_color(rgb(if on { c.accent } else { c.muted }))
                .bg(rgb(if on { c.accent } else { c.panel }))
                .when(on, |b| b.child(Icon::Check.draw(c.on_accent, 16.))),
        )
        .child(label)
        .on_click(click)
}

pub fn initials(name: &str, style: u8, side: f32, c: Colors) -> Div {
    let initials = name
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .filter_map(|s| s.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase();
    let color = c.avatars[usize::from(style.saturating_sub(1)) % c.avatars.len()];
    div()
        .size(px(side))
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(color))
        .text_color(rgb(c.on_accent))
        .text_size(px(side * 0.36))
        .child(if initials.is_empty() {
            "SC".into()
        } else {
            initials
        })
}
