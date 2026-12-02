use std::{env, path::Path, process::Command};

use anyhow::{Context, Result, ensure};

pub fn run(force: bool, dir: Option<&Path>, toolbelt: bool) -> Result<()> {
    let mut installer = Command::new("sh");
    installer.args(["-c", include_str!("../scripts/install-release.sh"), "lens"]);
    // Older personal installations predate the marker.
    let exe = env::current_exe().context("locate the running Lens executable")?;
    if let Some(bin) = exe.parent()
        && bin.file_name().is_some_and(|name| name == "bin")
        && let Some(root) = bin.parent()
        && (root.join(".lens-install").is_file()
            || env::var_os("HOME")
                .is_some_and(|home| Path::new(&home).join(".toolbelt/lens") == root))
    {
        installer.env("LENS_ACTIVE_HOME", root);
    } else {
        installer.env_remove("LENS_ACTIVE_HOME");
    }
    if let Some(path) = dir {
        installer.arg("--dir").arg(path);
    } else if toolbelt {
        installer.arg("--toolbelt");
    }
    if force {
        installer.arg("--force");
    }
    let status = installer.status().context("start the release installer")?;
    ensure!(status.success(), "release installer exited with {status}");
    Ok(())
}
