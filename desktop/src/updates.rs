//! GitHub Releases for portable desktops. Only explicit user actions stage and apply.
use semver::Version;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Error},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

const API: &str = "https://api.github.com/repos/MJKhaani/ShareCraft/releases";
pub const VERSION: &str = env!("SHARECRAFT_VERSION");
const LIMIT: u64 = 512 * 1024 * 1024;
#[derive(Clone, Debug)]
struct Release {
    version: Version,
    id: u64,
    size: u64,
    digest: String,
}

fn asset() -> String {
    let os = std::env::consts::OS;
    let ext = if matches!(os, "windows" | "macos") {
        "zip"
    } else {
        "tar.gz"
    };
    format!("sharecraft-desktop-{os}-{}.{ext}", std::env::consts::ARCH)
}
fn choose(data: &Value, current: &Version, name: &str) -> io::Result<Option<Release>> {
    let releases = data
        .as_array()
        .ok_or_else(|| Error::other("Invalid GitHub response"))?;
    let latest = releases
        .iter()
        .filter_map(|r| {
            if r["draft"].as_bool() != Some(false) {
                return None;
            }
            let v = Version::parse(r["tag_name"].as_str()?.strip_prefix('v')?).ok()?;
            if current.pre.is_empty() && (!v.pre.is_empty() || r["prerelease"] != false) {
                return None;
            }
            v.cmp_precedence(current).is_gt().then_some((v, r))
        })
        .max_by(|a, b| a.0.cmp_precedence(&b.0));
    let Some((version, r)) = latest else {
        return Ok(None);
    };
    let a = r["assets"]
        .as_array()
        .and_then(|list| list.iter().find(|a| a["name"] == name))
        .ok_or_else(|| Error::other("No matching desktop package for this release"))?;
    let digest = a["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| Error::other("Release has no SHA-256 digest"))?
        .to_ascii_lowercase();
    let id = a["id"].as_u64().ok_or_else(|| Error::other("Missing asset ID"))?;
    let size = a["size"]
        .as_u64()
        .filter(|n| *n > 0 && *n <= LIMIT)
        .ok_or_else(|| Error::other("Invalid download size"))?;
    Ok(Some(Release {
        version,
        id,
        size,
        digest,
    }))
}

fn tool(name: &str) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new(
            PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
                .join("System32")
                .join(format!("{name}.exe")),
        );
        c.creation_flags(0x08000000);
        c
    }
    #[cfg(not(windows))]
    {
        let path = Path::new("/usr/bin").join(name);
        Command::new(if path.exists() {
            path
        } else {
            Path::new("/usr/local/bin").join(name)
        })
    }
}
fn fetch(url: &str, to: &Path, max: u64, binary: bool) -> io::Result<()> {
    let status = tool("curl")
        .args([
            "-q",
            "--fail",
            "--silent",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "12",
            "--max-time",
            if binary { "600" } else { "35" },
            "--max-filesize",
            &max.to_string(),
            "-A",
            "ShareCraft-Desktop",
            "-H",
            if binary {
                "Accept: application/octet-stream"
            } else {
                "Accept: application/vnd.github+json"
            },
            "-o",
        ])
        .arg(to)
        .arg(url)
        .status()
        .map_err(|_| Error::other("Could not start system curl"))?;
    if !status.success() || fs::metadata(to)?.len() > max {
        return Err(Error::other(
            "GitHub request failed. Check connectivity or retry later.",
        ));
    }
    Ok(())
}
fn check() -> io::Result<Option<Release>> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("releases.json");
    fetch(&format!("{API}?per_page=30"), &file, 8 * 1024 * 1024, false)?;
    choose(
        &serde_json::from_slice(&fs::read(file)?)?,
        &Version::parse(VERSION).map_err(Error::other)?,
        &asset(),
    )
}
fn verify(path: &Path, r: &Release) -> io::Result<()> {
    let mut hash = Sha256::new();
    if io::copy(&mut fs::File::open(path)?, &mut hash)? != r.size
        || format!("{:x}", hash.finalize()) != r.digest
    {
        return Err(Error::other("Download failed SHA-256 or size verification"));
    }
    Ok(())
}
struct Stage {
    dir: TempDir,
    target: PathBuf,
    new: PathBuf,
}
fn stage(r: &Release) -> io::Result<Stage> {
    let exe = std::env::current_exe()?;
    let managed = Error::other("Use your package manager or download the portable release from GitHub");
    let (target, relative) = if cfg!(target_os = "macos") {
        let app = exe
            .ancestors()
            .nth(3)
            .filter(|p| {
                p.extension().is_some_and(|e| e == "app")
                    && exe.ends_with("Contents/MacOS/sharecraft-desktop")
            })
            .ok_or(managed)?;
        (app.to_owned(), "ShareCraft.app")
    } else {
        if exe.starts_with("/usr")
            || exe.starts_with("/opt")
            || exe
                .components()
                .any(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps"))
        {
            return Err(managed);
        }
        (
            exe,
            if cfg!(windows) {
                "ShareCraft/sharecraft-desktop.exe"
            } else {
                "ShareCraft/sharecraft-desktop"
            },
        )
    };
    let mut builder = tempfile::Builder::new();
    builder.prefix(".sharecraft-update-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let dir = builder
        .tempdir_in(target.parent().unwrap())
        .map_err(|_| Error::other("Install location is read-only. Use a writable portable installation."))?;
    let archive = dir.path().join(asset());
    fetch(&format!("{API}/assets/{}", r.id), &archive, r.size, true)?;
    verify(&archive, r)?;
    unpack(dir, target, relative, &archive)
}
fn unpack(dir: TempDir, target: PathBuf, relative: &str, archive: &Path) -> io::Result<Stage> {
    let status = if cfg!(target_os = "macos") {
        tool("ditto")
            .args(["-x", "-k"])
            .arg(&archive)
            .arg(dir.path())
            .status()?
    } else {
        tool("tar")
            .arg("-xf")
            .arg(&archive)
            .arg("-C")
            .arg(dir.path())
            .arg(relative)
            .status()?
    };
    let new = dir.path().join(relative);
    let bin = if cfg!(target_os = "macos") {
        new.join("Contents/MacOS/sharecraft-desktop")
    } else {
        new.clone()
    };
    if !status.success()
        || !bin.symlink_metadata()?.is_file()
        || !bin.canonicalize()?.starts_with(dir.path().canonicalize()?)
    {
        return Err(Error::other("Invalid desktop archive"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755))?;
    }
    fs::remove_file(archive)?;
    Ok(Stage { dir, target, new })
}

// Only fixed scripts run. All paths are data, including names containing spaces or quotes.
#[cfg(unix)]
const INSTALL: &str = include_str!("install_update.sh");
#[cfg(windows)]
const INSTALL: &str = include_str!("install_update.ps1");

/// Only the new primary instance reaches this point, after opening its window.
pub(super) fn acknowledge_startup() {
    let Some(dir) = std::env::var_os("SC_STARTUP_DIR").map(PathBuf::from) else {
        return;
    };
    if !dir
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with(".sharecraft-update-"))
    {
        return;
    }
    let marker = dir.join(format!("ready-{}", std::process::id()));
    if let Err(e) = fs::File::create_new(marker) {
        eprintln!("ShareCraft could not acknowledge startup: {e}");
    }
}

impl Stage {
    fn install(self) -> io::Result<()> {
        #[cfg(windows)]
        let mut cmd = tool(r"WindowsPowerShell\v1.0\powershell");
        #[cfg(windows)]
        cmd.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", INSTALL]);
        #[cfg(unix)]
        let mut cmd = Command::new("/bin/sh");
        #[cfg(unix)]
        cmd.args(["-c", &INSTALL.replace("\r\n", "\n")]);
        cmd.env("SC_PID", std::process::id().to_string())
            .env("SC_DIR", self.dir.path())
            .env("SC_TARGET", self.target)
            .env("SC_NEW", self.new)
            .env("SC_OS", std::env::consts::OS)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let _ = self.dir.keep();
        Ok(())
    }
}
enum Outcome {
    Checked(Option<Release>),
    Downloaded(Stage),
}
#[derive(Default)]
pub struct Updates {
    next: Option<Instant>,
    worker: Option<mpsc::Receiver<io::Result<Outcome>>>,
    release: Option<Release>,
    staged: Option<Stage>,
    message: String,
}
impl Updates {
    fn run(&mut self, download: bool) {
        if self.worker.is_some() || self.staged.is_some() {
            return;
        }
        let release = if download {
            self.release.clone()
        } else {
            self.release = None;
            None
        };
        self.next = Some(Instant::now() + Duration::from_secs(86400));
        self.message = if release.is_some() {
            "Downloading and verifying…"
        } else {
            "Checking GitHub Releases…"
        }
        .into();
        let (tx, rx) = mpsc::channel();
        match thread::Builder::new()
            .name("desktop-update".into())
            .spawn(move || {
                let _ = tx.send(match release {
                    Some(r) => stage(&r).map(Outcome::Downloaded),
                    None => check().map(Outcome::Checked),
                });
            }) {
            Ok(_) => self.worker = Some(rx),
            Err(e) => self.message = e.to_string(),
        }
    }
    pub fn poll(&mut self, auto: bool) -> Option<String> {
        if auto
            && self.release.is_none()
            && self.worker.is_none()
            && self.next.is_none_or(|t| Instant::now() >= t)
        {
            self.run(false);
        }
        let result = match self.worker.as_ref()?.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(_) => Err(Error::other("Update worker stopped")),
        };
        self.worker = None;
        self.message = match result {
            Ok(Outcome::Checked(None)) => "You’re up to date.".into(),
            Ok(Outcome::Checked(Some(r))) => {
                let msg = format!(
                    "ShareCraft {} available ({:.1} MB).",
                    r.version,
                    r.size as f64 / 1e6
                );
                self.release = Some(r);
                msg
            }
            Ok(Outcome::Downloaded(s)) => {
                self.staged = Some(s);
                "Update verified. Restart when ready.".into()
            }
            Err(e) => format!("Update failed. {e}"),
        };
        self.release
            .as_ref()
            .map(|_| format!("{} Settings → About", self.message))
    }
}
use super::{Colors, Desktop, button, panel, subtitle, switch};
use gpui::{Context, Div, ParentElement, Styled, div, prelude::FluentBuilder};
impl Desktop {
    pub(super) fn update_panel(&self, c: Colors, cx: &mut Context<Self>) -> Div {
        let u = &self.updates;
        let mut actions = div().flex().flex_wrap().gap_2();
        if u.staged.is_some() {
            actions = actions.child(button(
                "install-update",
                "Install and restart",
                c,
                true,
                cx.listener(|this, _, _, cx| {
                    let busy = this.tray_status().has_work()
                        || this.quit_prompt
                        || this.preflight.busy()
                        || this.opening_picker
                        || !this.pending_files.is_empty()
                        || !this.draft.is_empty();
                    #[cfg(feature = "remote-connectivity")]
                    let busy = busy || this.remote_job.is_some() || !this.remote_text.is_empty();
                    #[cfg(target_os = "macos")]
                    let busy = busy || this.share_inbox.busy();
                    if busy {
                        this.updates.message = "Finish transfers and clear drafts before restarting.".into();
                    } else if let Some(stage) = this.updates.staged.take() {
                        match stage.install() {
                            Ok(()) => {
                                this.close_policy.set(false);
                                cx.quit();
                            }
                            Err(e) => this.updates.message = format!("Could not start installer. {e}"),
                        }
                    }
                    cx.notify();
                }),
            ));
        } else if u.worker.is_none() {
            actions = actions
                .child(button(
                    "check-update",
                    "Check for updates",
                    c,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.updates.run(false);
                        cx.notify();
                    }),
                ))
                .when(u.release.is_some(), |a| {
                    a.child(button(
                        "download-update",
                        "Download update",
                        c,
                        true,
                        cx.listener(|this, _, _, cx| {
                            this.updates.run(true);
                            cx.notify();
                        }),
                    ))
                });
        }
        panel(c)
            .child("Software updates")
            .child(switch(
                "auto-updates",
                "Check GitHub at startup and daily",
                c,
                self.rt.settings.check_updates,
                cx.listener(|this, _, _, cx| {
                    let mut next = this.rt.settings.clone();
                    next.check_updates = !next.check_updates;
                    this.save(next);
                    cx.notify();
                }),
            ))
            .when(!u.message.is_empty(), |p| p.child(subtitle(u.message.clone(), c)))
            .child(actions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn release_selection_and_integrity() {
        let bytes = b"release";
        let name = asset();
        let mut response = json!([
            {"draft":true,"tag_name":"v5.0.0"},
            {"draft":false,"prerelease":true,"tag_name":"v1.2.0-alpha.9"},
            {"draft":false,"prerelease":true,"tag_name":"v1.2.0-alpha.10","assets":[
                {"name":"other.zip"},
                {"name":name,"size":bytes.len(),"id":3,"digest":format!("sha256:{:x}",Sha256::digest(bytes))}]}
        ]);
        let current = Version::parse("1.2.0-alpha.8").unwrap();
        let r = choose(&response, &current, &name).unwrap().unwrap();
        assert_eq!(r.id, 3);
        assert!(choose(&response, &r.version, &name).unwrap().is_none());
        assert!(
            choose(&response, &Version::new(1, 1, 0), &name)
                .unwrap()
                .is_none()
        );
        assert!(choose(&response, &current, "other.zip").is_err());
        let file = tempfile::NamedTempFile::new().unwrap();
        fs::write(file.path(), bytes).unwrap();
        verify(file.path(), &r).unwrap();
        fs::write(file.path(), b"changed").unwrap();
        assert!(verify(file.path(), &r).is_err());
        response[2]["assets"][1]["digest"] = Value::Null;
        assert!(choose(&response, &current, &name).is_err());
        let mut u = Updates::default();
        assert!(u.poll(false).is_none() && u.worker.is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn portable_installer_restarts_new_or_restores_previous() {
        use std::os::unix::fs::PermissionsExt;
        for case in ["success", "missing", "interpreter", "crash", "timeout"] {
            let root = tempfile::Builder::new()
                .prefix("ShareCraft's test ")
                .tempdir()
                .unwrap();
            let target = root.path().join("app");
            let marker = root.path().join("started");
            fs::write(&target, "#!/bin/sh\necho old > \"$MARKER\"\n").unwrap();
            fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
            let dir = tempfile::tempdir_in(root.path()).unwrap();
            let rel = "ShareCraft/sharecraft-desktop";
            fs::create_dir(root.path().join("ShareCraft")).unwrap();
            fs::write(root.path().join(rel), "#!/bin/sh\necho new > \"$MARKER\"\n").unwrap();
            let archive = dir.path().join(asset());
            assert!(
                tool("tar")
                    .current_dir(root.path())
                    .arg("-czf")
                    .arg(&archive)
                    .arg(rel)
                    .status()
                    .unwrap()
                    .success()
            );
            let staged = unpack(dir, target, rel, &archive).unwrap();
            let script = match case {
                "missing" => None,
                "interpreter" => Some("#!/missing-interpreter\n"),
                "crash" => Some("#!/bin/sh\nexit 2\n"),
                "timeout" => Some("#!/bin/sh\nexec sleep 10\n"),
                _ => Some("#!/bin/sh\necho new > \"$MARKER\"\ntouch \"$SC_STARTUP_DIR/ready-$$\"\nsleep 2\n"),
            };
            if let Some(script) = script {
                fs::write(&staged.new, script).unwrap();
            } else {
                fs::remove_file(&staged.new).unwrap();
            }
            let installer = INSTALL.replace("remaining=45", "remaining=3");
            let out = Command::new("/bin/sh")
                .args(["-c", &installer])
                .env("SC_PID", "2147483647")
                .env("SC_OS", "linux")
                .env("MARKER", &marker)
                .env("SC_DIR", staged.dir.path())
                .env("SC_TARGET", &staged.target)
                .env("SC_NEW", &staged.new)
                .output()
                .unwrap();
            assert_eq!(out.status.success(), case == "success", "{case}");
            assert_eq!(staged.dir.path().exists(), case != "success");
            if case != "success" {
                assert!(fs::read_to_string(&staged.target).unwrap().contains("echo old"));
            }
            assert_eq!(
                fs::read_to_string(marker).unwrap().trim(),
                if case == "success" { "new" } else { "old" }
            );
        }
    }
}
