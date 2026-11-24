use std::process::Command;

use anyhow::{Context, Result, ensure};

pub fn run(force: bool) -> Result<()> {
    let mut installer = Command::new("sh");
    installer.args(["-c", include_str!("../scripts/install-release.sh"), "lens"]);
    if force {
        installer.arg("--force");
    }
    let status = installer.status().context("start the release installer")?;
    ensure!(status.success(), "release installer exited with {status}");
    Ok(())
}
