use std::process::Command;

fn git(arguments: &[&str]) -> Option<String> {
    let answer = Command::new("git").args(arguments).output().ok()?;
    let text = String::from_utf8(answer.stdout).ok()?;
    let text = text.trim();
    (answer.status.success() && !text.is_empty()).then(|| text.to_owned())
}

/// The commit of this build, so that two builds with the same version can be
/// told apart. Nothing in a copy without git.
fn commit() -> String {
    println!("cargo:rerun-if-env-changed=LAUNCHER_COMMIT");
    for name in ["HEAD", "logs/HEAD"] {
        if let Some(file) = git(&["rev-parse", "--git-path", name]) {
            println!("cargo:rerun-if-changed={file}");
        }
    }
    let commit = std::env::var("LAUNCHER_COMMIT").ok();
    let commit = commit.filter(|commit| !commit.is_empty());
    let commit = commit.or_else(|| git(&["rev-parse", "HEAD"]));
    commit.unwrap_or_default().chars().take(7).collect()
}

fn main() {
    println!("cargo:rustc-env=LAUNCHER_BUILD={}", commit());
    println!("cargo:rerun-if-env-changed=LAUNCHER_RELEASE");
    tauri_build::build();
}
