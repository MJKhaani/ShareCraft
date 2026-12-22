//! Make otherwise identical alpha builds distinguishable in About and --version.
use std::process::Command;
fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/platform_log.c");
        cc::Build::new()
            .file("src/platform_log.c")
            .compile("sharecraft_log");
    }
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=windows/sharecraft.rc");
        println!("cargo:rerun-if-changed=windows/sharecraft.ico");
        embed_resource::compile("windows/sharecraft.rc", embed_resource::NONE)
            .manifest_required()
            .expect("embed the ShareCraft window icon");
    }
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");
    println!("cargo:rerun-if-env-changed=GITHUB_REF");
    let tag = std::env::var("GITHUB_REF").unwrap_or_default();
    let version = tag
        .strip_prefix("refs/tags/v")
        .filter(|v| {
            !v.is_empty()
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".+-".contains(&b))
        })
        .unwrap_or(env!("CARGO_PKG_VERSION"));
    println!("cargo:rustc-env=SHARECRAFT_VERSION={version}");
    let mut refs = vec!["HEAD".to_string(), "packed-refs".to_string()];
    if let Some(branch) = git(&["symbolic-ref", "-q", "HEAD"]) {
        refs.push(branch)
    }
    for name in refs {
        if let Some(path) = git(&["rev-parse", "--git-path", &name])
            && std::path::Path::new(&path).exists()
        {
            println!("cargo:rerun-if-changed={path}");
        }
    }
    let hash = git(&["rev-parse", "--verify", "HEAD"])
        .or_else(|| std::env::var("GITHUB_SHA").ok())
        .filter(|s| s.len() >= 8 && s.bytes().all(|c| c.is_ascii_hexdigit()));
    let revision = hash.as_ref().map(|s| &s[..8]).unwrap_or("source");
    println!("cargo:rustc-env=SHARECRAFT_REVISION={revision}");
}
