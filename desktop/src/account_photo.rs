//! Read the current account picture. Only explicit imports persist a thumbnail.
#[cfg(target_os = "macos")]
use super::photo::decode;
use super::photo::thumbnail;
use std::{io, path::PathBuf};

fn missing() -> io::Error {
    io::Error::other("No readable account picture. Choose a local PNG or JPEG instead.")
}

#[cfg(unix)]
fn username() -> io::Result<String> {
    let out = std::process::Command::new("/usr/bin/id")
        .arg("-un")
        .output()?;
    let name = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if !out.status.success() || name.is_empty() || name.contains('/') || name == ".." || name == "."
    {
        return Err(missing());
    }
    Ok(name)
}

#[cfg(target_os = "macos")]
pub fn load() -> io::Result<Vec<u8>> {
    let record = format!("/Users/{}", username()?);
    let read = |field: &str| {
        std::process::Command::new("/usr/bin/dscl")
            .args([".", "-read", &record, field])
            .output()
    };
    if let Ok(out) = read("JPEGPhoto") {
        if out.status.success()
            && let Some(bytes) = jpeg_photo(&out.stdout)
            && let Ok(image) = decode(bytes)
        {
            return Ok(image);
        }
    }
    let out = read("Picture")?;
    let text = String::from_utf8_lossy(&out.stdout);
    let path = PathBuf::from(attribute(&text, "Picture:").ok_or_else(missing)?.trim());
    if !out.status.success() || !path.is_absolute() {
        return Err(missing());
    }
    if let Ok(image) = thumbnail(&path) {
        return Ok(image);
    }
    // Built-in macOS portraits also ship as HEIC and TIFF. Convert only
    // system-provided artwork, using a private directory for the temporary PNG.
    let path = path.canonicalize()?;
    if !path.starts_with("/Library/User Pictures")
        && !path.starts_with("/System/Library/User Pictures")
    {
        return Err(missing());
    }
    let tmp = tempfile::tempdir()?;
    let dest = tmp.path().join("avatar.png");
    let converted = std::process::Command::new("/usr/bin/sips")
        .args(["-s", "format", "png", "-Z", "512"])
        .arg(path)
        .arg("--out")
        .arg(&dest)
        .output()?;
    if !converted.status.success() {
        return Err(missing());
    }
    thumbnail(&dest)
}

#[cfg(any(target_os = "macos", test))]
fn attribute<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let text = text.trim_start();
    text.strip_prefix("dsAttrTypeStandard:")
        .unwrap_or(text)
        .strip_prefix(key)
}
#[test]
fn directory_service_attribute_names() {
    assert_eq!(
        jpeg_photo(b" dsAttrTypeStandard:JPEGPhoto: ff d8"),
        Some(vec![255, 216])
    );
    assert_eq!(
        attribute("dsAttrTypeStandard:Picture: /a.png", "Picture:"),
        Some(" /a.png")
    );
}
#[cfg(any(target_os = "macos", test))]
fn jpeg_photo(data: &[u8]) -> Option<Vec<u8>> {
    let data = attribute(std::str::from_utf8(data).ok()?, "JPEGPhoto:")?;
    let mut result = Vec::new();
    let mut high = None;
    for c in data.chars().filter(|c| !c.is_ascii_whitespace()) {
        let digit = c.to_digit(16)? as u8;
        if let Some(first) = high.take() {
            if result.len() >= 12 * 1024 * 1024 {
                return None;
            }
            result.push(first * 16 + digit);
        } else {
            high = Some(digit)
        }
    }
    (high.is_none() && !result.is_empty()).then_some(result)
}

#[cfg(windows)]
fn native_picture() -> Option<Vec<u8>> {
    use windows::{
        Storage::{FileAccessMode, Streams::{DataReader, IRandomAccessStream}},
        System::{User, UserPictureSize},
        core::Interface,
        System::UserProfile::{AccountPictureKind, UserInformation},
        Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    };

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // Balance only our successful initialization on this worker thread.
            unsafe { RoUninitialize() };
        }
    }
    let _apartment = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.ok().map(|_| Apartment);
    // Some accounts return brokered files without an accessible filesystem path.
    let decode_stream = |stream: IRandomAccessStream| -> Option<Vec<u8>> {
        let count = u32::try_from(stream.Size().ok()?).ok()?;
        if !(1..=12 * 1024 * 1024).contains(&count) {
            return None;
        }
        let input = stream.GetInputStreamAt(0).ok()?;
        let reader = DataReader::CreateDataReader(&input).ok()?;
        if reader.LoadAsync(count).ok()?.join().ok()? != count {
            return None;
        }
        let mut bytes = vec![0; count as usize];
        reader.ReadBytes(&mut bytes).ok()?;
        super::photo::decode(bytes).ok()
    };
    let current_user = || -> Option<Vec<u8>> {
        let user = User::GetDefault().ok()?;
        let source = user.GetPictureAsync(UserPictureSize::Size208x208).ok()?.join().ok()?;
        let picture = source.OpenReadAsync().ok()?.join().ok()?;
        decode_stream(picture.cast().ok()?)
    };
    if let Some(pixels) = current_user() {
        return Some(pixels);
    }
    for kind in [AccountPictureKind::LargeImage, AccountPictureKind::SmallImage] {
        let read = || -> Option<Vec<u8>> {
            let file = UserInformation::GetAccountPicture(kind).ok()?;
            decode_stream(file.OpenAsync(FileAccessMode::Read).ok()?.join().ok()?)
        };
        if let Some(pixels) = read() {
            return Some(pixels);
        }
    }
    None
}

#[cfg(windows)]
pub fn load() -> io::Result<Vec<u8>> {
    use std::os::windows::process::CommandExt;
    if let Some(pixels) = native_picture() {
        return Ok(pixels);
    }
    // The command is constant. Registry values are returned as data only.
    let script = r#"[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
$sid=[Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$account=Get-ItemProperty -LiteralPath "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AccountPicture\Users\$sid" -ErrorAction SilentlyContinue
foreach($size in 192,240,448,96,64,48,40,32){$p=$account."Image$size";if($p){Write-Output ([Environment]::ExpandEnvironmentVariables($p))}}
# A missing registry key need not mean the account has no cached image.
$folder=Join-Path $env:PUBLIC "AccountPictures\$sid"
Get-ChildItem -LiteralPath $folder -File -Force -ErrorAction SilentlyContinue |
    Where-Object { $_.Extension -in '.png','.jpg','.jpeg' } |
    Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 12 -ExpandProperty FullName
exit 0"#;
    let shell = PathBuf::from(std::env::var_os("SystemRoot").ok_or_else(missing)?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let out = std::process::Command::new(shell)
        .creation_flags(0x08000000)
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()?;
    if out.status.success() {
        for path in String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(PathBuf::from)
        {
            if path.is_absolute()
                && let Ok(image) = thumbnail(&path)
            {
                return Ok(image);
            }
        }
    }
    Err(missing())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn load() -> io::Result<Vec<u8>> {
    let mut paths = Vec::new();
    if let Ok(name) = username() {
        paths.push(PathBuf::from("/var/lib/AccountsService/icons").join(name));
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        paths.extend([home.join(".face"), home.join(".face.icon")]);
    }
    paths
        .iter()
        .find_map(|path| thumbnail(path).ok())
        .ok_or_else(missing)
}

#[cfg(test)]
#[test]
fn directory_photo_accepts_only_complete_hex() {
    assert_eq!(
        jpeg_photo(b"JPEGPhoto:\n ff d8 FF 00"),
        Some(vec![255, 216, 255, 0])
    );
    for invalid in [
        "JPEGPhoto:",
        "JPEGPhoto: 0",
        "JPEGPhoto: /path",
        "Picture: 00",
    ] {
        assert!(jpeg_photo(invalid.as_bytes()).is_none())
    }
}
