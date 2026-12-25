//! Installs WinGet, which LTSC does not ship, and then uses it to install apps.

use crate::shell::{hidden, system_command};
use anyhow::{Context, Result, bail, ensure};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::Foundation::Uri;
use windows::Management::Deployment::{AddPackageOptions, PackageManager};
use windows::Win32::Foundation::ERROR_INSTALL_PACKAGE_DOWNGRADE;
use windows::core::HSTRING;

const RELEASE: &str = "https://github.com/microsoft/winget-cli/releases/latest/download";
const BUNDLE: &str = "Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.msixbundle";
const DEPENDENCIES: &str = "DesktopAppInstaller_Dependencies.zip";

fn winget() -> Result<Command> {
    let apps = std::env::var_os("LOCALAPPDATA").context("This account has no app data folder.")?;
    Ok(hidden(
        PathBuf::from(apps).join(r"Microsoft\WindowsApps\winget.exe"),
    ))
}

/// The installed version, such as `v1.12.350`.
pub fn version() -> Result<String> {
    let output = winget()?.arg("--version").output()?;
    ensure!(
        output.status.success(),
        "WinGet stopped with {}.",
        output.status
    );
    Ok(String::from_utf8_lossy(&output.stdout).trim().into())
}

/// Installs or updates WinGet for this account. Windows itself refuses a package whose signature
/// does not check out, so the downloads need no separate verification.
pub fn install(progress: impl Fn(String)) -> Result<String> {
    let folder = TempFolder::create()?;
    let bundle = download(BUNDLE, &folder.0, &progress)?;
    let archive = download(DEPENDENCIES, &folder.0, &progress)?;

    progress("Installing…".into());
    let unpacked = system_command("tar.exe")
        .arg("-xf")
        .arg(&archive)
        .arg("-C")
        .arg(&folder.0)
        .output()?;
    ensure!(
        unpacked.status.success(),
        "Could not unpack the WinGet dependencies."
    );

    let options = AddPackageOptions::new()?;
    // WinGet may be open in a terminal while it is being updated.
    options.SetForceAppShutdown(true)?;
    for entry in fs::read_dir(folder.0.join("x64"))? {
        options
            .DependencyPackageUris()?
            .Append(&uri(&entry?.path())?)?;
    }
    let result = PackageManager::new()?
        .AddPackageByUriAsync(&uri(&bundle)?, &options)?
        .join()?;
    let code = result.ExtendedErrorCode()?;
    if code.is_err() && code != ERROR_INSTALL_PACKAGE_DOWNGRADE.to_hresult() {
        bail!("{}", result.ErrorText()?);
    }

    // The winget command can take a moment to appear after the package is registered.
    let mut found = version();
    for _ in 0..20 {
        if found.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
        found = version();
    }
    found.context("WinGet is installed but does not start yet. Sign out and in, then try again")
}

fn uri(path: &Path) -> Result<Uri> {
    Ok(Uri::CreateUri(&HSTRING::from(path))?)
}

fn download(name: &str, folder: &Path, progress: &impl Fn(String)) -> Result<PathBuf> {
    let path = folder.join(name);
    let mut curl = system_command("curl.exe")
        .args([
            "--fail",
            "--location",
            "--silent",
            "--retry",
            "3",
            "--output",
        ])
        .arg(&path)
        .arg(format!("{RELEASE}/{name}"))
        .spawn()?;
    let status = loop {
        if let Some(status) = curl.try_wait()? {
            break status;
        }
        let bytes = fs::metadata(&path).map_or(0, |file| file.len());
        progress(format!("Downloading… {} MB", bytes / 1_000_000));
        std::thread::sleep(Duration::from_millis(250));
    };
    ensure!(
        status.success(),
        "Could not download WinGet. Check the internet connection."
    );
    Ok(path)
}

struct TempFolder(PathBuf);

impl TempFolder {
    fn create() -> Result<Self> {
        let path = std::env::temp_dir().join(format!("postinstall-{}", std::process::id()));
        fs::create_dir_all(&path)?;
        Ok(Self(path))
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The ids of all installed apps that WinGet knows, whether or not it installed them.
pub fn installed_apps() -> Result<HashSet<String>> {
    let output = winget()?
        .args(["list", "--source", "winget", "--disable-interactivity"])
        .stdin(Stdio::null())
        .output()?;
    Ok(words(&output.stdout))
}

/// WinGet only prints a table for people. App ids contain no spaces, so matching whole words
/// finds them without depending on the table's layout or language.
fn words(output: &[u8]) -> HashSet<String> {
    String::from_utf8_lossy(output)
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

pub fn install_app(id: &str) -> Result<()> {
    let output = winget()?
        .args(["install", "--exact", "--id", id, "--source", "winget"])
        .args(["--silent", "--disable-interactivity"])
        .args(["--accept-package-agreements", "--accept-source-agreements"])
        .stdin(Stdio::null())
        .output()?;
    if output.status.success() {
        return Ok(());
    }
    // WinGet explains failures on the last line it prints.
    let text = String::from_utf8_lossy(&output.stdout);
    match text.lines().map(str::trim).rfind(|line| !line.is_empty()) {
        Some(reason) => bail!("{reason}"),
        None => bail!("WinGet stopped with {}.", output.status),
    }
}
