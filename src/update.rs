use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, ensure};

pub fn run(force: bool, dir: Option<&Path>, toolbelt: bool, verbose: bool) -> Result<()> {
    let root = match dir {
        Some(path) => path.to_path_buf(),
        None if toolbelt => user_home()?.join(".toolbelt/lens"),
        None => active_home()?,
    };
    if verbose {
        eprintln!("Lens installation: {}", root.display());
    }
    let mut installer = Command::new("sh");
    installer
        .args(["-c", include_str!("../scripts/install-release.sh"), "lens"])
        .arg("--dir")
        .arg(root);
    if force {
        installer.arg("--force");
    }
    let status = installer.status().context("start the release installer")?;
    ensure!(status.success(), "release installer exited with {status}");
    Ok(())
}

fn active_home() -> Result<PathBuf> {
    if let Some(root) = env::var_os("LENS_HOME").filter(|root| !root.is_empty()) {
        return Ok(root.into());
    }
    let home = user_home()?;
    let public = home.join(".lens");
    let executable = env::current_exe()?.canonicalize()?;
    if let Some(bin) = executable.parent()
        && bin.file_name().is_some_and(|name| name == "bin")
        && let Some(root) = bin.parent()
        && (root == public
            || root == home.join(".toolbelt/lens")
            || root
                .join(".lens-install")
                .symlink_metadata()
                .is_ok_and(|m| m.is_file()))
    {
        return Ok(root.into());
    }
    Ok(public)
}

fn user_home() -> Result<PathBuf> {
    env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .context("HOME is required to locate the Lens installation")
}
