//! Make otherwise identical alpha builds distinguishable in About and --version.
use std::process::Command;
fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");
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
