//! XDG shared MIME database and installed icon themes. No GTK display required.
use super::*;
use gpui::ImageFormat;
use std::{collections::HashMap, env, fs, sync::LazyLock};

struct Theme {
    roots: Vec<PathBuf>,
    extensions: HashMap<String, (u16, String)>,
    generic: HashMap<String, String>,
}
static THEME: LazyLock<Theme> = LazyLock::new(Theme::load);

fn theme_name() -> String {
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"));
    if env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .contains("KDE")
    {
        if let Ok(file) = fs::read_to_string(config.join("kdeglobals")) {
            if let Some(value) = file.split("[Icons]").nth(1).and_then(|v| {
                v.lines()
                    .take_while(|s| !s.starts_with('['))
                    .find_map(|s| s.strip_prefix("Theme="))
            }) {
                return value.trim().into();
            }
        }
        return "breeze".into();
    }
    if let Ok(file) = fs::read_to_string(config.join("gtk-3.0/settings.ini")) {
        for line in file.lines() {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == "gtk-icon-theme-name" {
                    return v.trim().trim_matches('"').into();
                }
            }
        }
    }
    std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "icon-theme"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim()
                .trim_matches('\'')
                .to_owned()
        })
        .unwrap_or_else(|| "Adwaita".into())
}
impl Theme {
    fn load() -> Self {
        let home = PathBuf::from(env::var_os("HOME").unwrap_or_default());
        let mut data = vec![
            env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".local/share")),
        ];
        data.extend(
            env::split_paths(
                &env::var_os("XDG_DATA_DIRS")
                    .unwrap_or_else(|| "/usr/local/share:/usr/share".into()),
            )
            .filter(|p| p.is_absolute()),
        );
        let mut icons = vec![home.join(".icons")];
        icons.extend(data.iter().map(|p| p.join("icons")));
        let mut theme = Self {
            roots: vec![],
            extensions: HashMap::new(),
            generic: HashMap::new(),
        };
        for dir in data.iter().rev() {
            if let Ok(globs) = fs::read_to_string(dir.join("mime/globs2")) {
                for line in globs.lines() {
                    let mut fields = line.split(':');
                    if let (Some(weight), Some(mime), Some(pattern)) = (
                        fields.next().and_then(|s| s.parse::<u16>().ok()),
                        fields.next(),
                        fields.next().and_then(|s| s.strip_prefix("*.")),
                    ) {
                        let key = pattern.to_ascii_lowercase();
                        if theme.extensions.get(&key).is_none_or(|(w, _)| *w <= weight) {
                            theme.extensions.insert(key, (weight, mime.into()));
                        }
                    }
                }
            }
            if let Ok(file) = fs::read_to_string(dir.join("mime/generic-icons")) {
                theme.generic.extend(
                    file.lines()
                        .filter_map(|s| s.split_once(':'))
                        .map(|(k, v)| (k.to_owned(), v.to_owned())),
                );
            }
        }
        let mut names = vec![theme_name()];
        for i in 0..16 {
            let Some(name) = names.get(i).cloned() else {
                break;
            };
            if name.contains('/') || name.starts_with('.') || name.is_empty() {
                continue;
            }
            for root in &icons {
                let dir = root.join(&name);
                if let Ok(index) = fs::read_to_string(dir.join("index.theme")) {
                    if let Some(parents) = index.lines().find_map(|s| s.strip_prefix("Inherits=")) {
                        for parent in parents.split(',').map(str::trim) {
                            if !names.iter().any(|s| s == parent) {
                                names.push(parent.into());
                            }
                        }
                    }
                }
                if dir.is_dir() {
                    theme.roots.push(dir);
                }
            }
        }
        for fallback in ["Adwaita", "hicolor"] {
            for root in &icons {
                let dir = root.join(fallback);
                if dir.is_dir() && !theme.roots.contains(&dir) {
                    theme.roots.push(dir);
                }
            }
        }
        theme
    }
    fn find(&self, name: &str, section: &str) -> Option<Image> {
        if name.contains('/') || name.starts_with('.') {
            return None;
        }
        for root in &self.roots {
            for size in [
                "64", "48", "scalable", "96", "128", "32", "256", "24", "22", "16",
            ] {
                let dim = if size == "scalable" {
                    size.to_owned()
                } else {
                    format!("{size}x{size}")
                };
                for folder in [
                    format!("{dim}/{section}"),
                    format!("{section}/{size}"),
                    format!("{section}/{dim}"),
                    format!("{size}/{section}"),
                ] {
                    for (ext, format) in [("svg", ImageFormat::Svg), ("png", ImageFormat::Png)] {
                        let path = root.join(&folder).join(format!("{name}.{ext}"));
                        if let Ok(bytes) = fs::read(path) {
                            return Some(Image::from_bytes(format, bytes));
                        }
                    }
                }
            }
        }
        None
    }
}
pub(super) fn lookup(kind: &Kind) -> Option<Image> {
    lookup_in(&THEME, kind)
}
fn lookup_in(t: &Theme, kind: &Kind) -> Option<Image> {
    match kind {
        Kind::Folder => t
            .find("folder", "places")
            .or_else(|| t.find("inode-directory", "mimetypes")),
        Kind::File(ext) => {
            let mime = t
                .extensions
                .get(ext)
                .map(|(_, m)| m.as_str())
                .unwrap_or("application/octet-stream");
            let category = mime.split('/').next()?;
            t.find(&mime.replace('/', "-"), "mimetypes")
                .or_else(|| {
                    t.generic
                        .get(mime)
                        .and_then(|name| t.find(name, "mimetypes"))
                })
                .or_else(|| t.find(&format!("{category}-x-generic"), "mimetypes"))
                .or_else(|| t.find("text-x-generic", "mimetypes"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uses_mime_then_generic_and_distinguishes_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("scalable/mimetypes");
        fs::create_dir_all(&dir).unwrap();
        for name in ["application-pdf", "x-office-document", "inode-directory"] {
            fs::write(dir.join(format!("{name}.svg")), name).unwrap();
        }
        let theme = Theme {
            roots: vec![tmp.path().into()],
            extensions: HashMap::from([("pdf".into(), (50, "application/pdf".into()))]),
            generic: HashMap::from([("application/pdf".into(), "x-office-document".into())]),
        };
        let pdf = Kind::file(Path::new("a.PDF"));
        assert_eq!(lookup_in(&theme, &pdf).unwrap().bytes, b"application-pdf");
        fs::remove_file(dir.join("application-pdf.svg")).unwrap();
        assert_eq!(lookup_in(&theme, &pdf).unwrap().bytes, b"x-office-document");
        assert_eq!(
            lookup_in(&theme, &Kind::Folder).unwrap().bytes,
            b"inode-directory"
        );
    }
    #[test]
    #[ignore = "requires an installed XDG desktop icon theme"]
    fn installed_theme() {
        let folder = lookup(&Kind::Folder).unwrap();
        let pdf = lookup(&Kind::file(Path::new("report.pdf"))).unwrap();
        let photo = lookup(&Kind::file(Path::new("photo.png"))).unwrap();
        assert_ne!(folder.bytes, pdf.bytes);
        assert_ne!(pdf.bytes, photo.bytes);
    }
}
