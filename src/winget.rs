//! Installs WinGet, which LTSC does not ship, and then uses it to install apps.

use crate::elevate;
use crate::shell::{hidden, system_command, windows_dir};
use anyhow::{Context, Error, Result, bail, ensure};
use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::Win32::Foundation::{ERROR_INSTALL_PACKAGE_DOWNGRADE, ERROR_NETWORK_UNREACHABLE};
use windows::core::HRESULT;

const RELEASE: &str = "https://github.com/microsoft/winget-cli/releases/latest/download";
const RELEASE_INFO: &str = "https://api.github.com/repos/microsoft/winget-cli/releases/latest";
const FAMILY: &str = "Microsoft.DesktopAppInstaller_8wekyb3d8bbwe";
const BUNDLE: &str = "Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.msixbundle";
const DEPENDENCIES: &str = "DesktopAppInstaller_Dependencies.zip";
const CATALOG: &str = "https://cdn.winget.microsoft.com/cache/source2.msix";
const LICENSE: &str = "License1.xml";
/// The folder in the dependencies archive that holds the packages for this kind of PC.
const UNPACKED: &str = "x64";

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

/// Installs or updates WinGet. Editions without the Store, such as LTSC, only run it with the license
/// file from the same release, and only an administrator can add that.
pub fn install(progress: impl Fn(String)) -> Result<String> {
    progress("Downloading and installing…".into());
    elevate::provision_winget(|| progress(provision_progress()))?;
    register()?;

    // The winget command can take a moment to appear.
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

/// Activates the package for this account, which Windows would do at the next sign-in, and adds WinGet's
/// app catalog, which is often still missing on a new account. This is a separate process because
/// Windows' deployment library can crash the one that updates an existing WinGet.
fn register() -> Result<()> {
    let script = format!(
        "$ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue'
        try {{
            Add-AppxPackage -RegisterByFamilyName -MainPackage {FAMILY}
            Add-AppxPackage {CATALOG}
        }} catch {{ $_.Exception.Message; exit 1 }}"
    );
    let output = system_command(r"WindowsPowerShell\v1.0\powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        // Started from PowerShell 7, this would point to modules that Windows PowerShell can't use.
        .env_remove("PSModulePath")
        .stdin(Stdio::null())
        .output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout).trim()
    );
    Ok(())
}

/// Where the elevated part works. Only administrators can write to the Windows folder, so no other
/// program can swap a file before it is installed, but the window can still see how far it is.
fn staging() -> PathBuf {
    windows_dir().join("postinstall-winget")
}

/// The elevated part of [`install`].
pub fn provision() -> Result<()> {
    let folder = Staging::create()?;
    let folder = &folder.0;
    download(&license_url()?, &folder.join(LICENSE))?;
    for name in [BUNDLE, DEPENDENCIES] {
        download(&format!("{RELEASE}/{name}"), &folder.join(name))?;
    }
    let unpacked = system_command("tar.exe")
        .arg("-xf")
        .arg(folder.join(DEPENDENCIES))
        .arg("-C")
        .arg(folder)
        .status()?;
    ensure!(
        unpacked.success(),
        "Could not unpack the WinGet dependencies."
    );

    let option = |name: &str, path: &Path| {
        let mut option = OsString::from(name);
        option.push(path);
        option
    };
    let mut dism = system_command("dism.exe");
    dism.args(["/Online", "/Add-ProvisionedAppxPackage"])
        .arg(option("/PackagePath:", &folder.join(BUNDLE)))
        .arg(option("/LicensePath:", &folder.join(LICENSE)));
    for entry in fs::read_dir(folder.join(UNPACKED))? {
        dism.arg(option("/DependencyPackagePath:", &entry?.path()));
    }
    dism.arg("/Region:all");
    let code = HRESULT::from_win32(dism.status()?.code().unwrap_or(1) as u32);
    if code != ERROR_INSTALL_PACKAGE_DOWNGRADE.to_hresult() {
        code.ok()?;
    }
    Ok(())
}

/// What the window can tell about [`provision`] while that runs in the elevated helper.
fn provision_progress() -> String {
    let folder = staging();
    if folder.join(UNPACKED).exists() {
        return "Installing…".into();
    }
    let size = |name| fs::metadata(folder.join(name)).map_or(0, |file| file.len());
    let megabytes = (size(BUNDLE) + size(DEPENDENCIES)) / 1_000_000;
    format!("Downloading… {megabytes} MB")
}

/// The license has a different name in every release.
fn license_url() -> Result<String> {
    let info = curl(RELEASE_INFO).output()?;
    String::from_utf8_lossy(&info.stdout)
        .split('"')
        .find(|text| text.starts_with("https://") && text.ends_with("_License1.xml"))
        .map(str::to_owned)
        .ok_or_else(offline)
}

fn download(url: &str, path: &Path) -> Result<()> {
    let status = curl(url).arg("--output").arg(path).status()?;
    if !status.success() {
        return Err(offline());
    }
    Ok(())
}

fn curl(url: &str) -> Command {
    let mut curl = system_command("curl.exe");
    // The first option ignores the user's curl settings, which must not steer an elevated download.
    curl.args(["--disable", "--fail", "--location", "--silent"])
        .args(["--retry", "3", url]);
    curl
}

/// A Windows error, because the elevated helper can only report those.
fn offline() -> Error {
    windows::core::Error::from(ERROR_NETWORK_UNREACHABLE.to_hresult()).into()
}

struct Staging(PathBuf);

impl Staging {
    fn create() -> Result<Self> {
        let path = staging();
        // A forced shutdown can leave an old one behind.
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Staging {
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
    // WinGet also reports an error if the app is up to date or wants a restart.
    if output.status.success() || installed_apps().is_ok_and(|apps| apps.contains(id)) {
        return Ok(());
    }
    // WinGet explains failures on the last line it prints.
    let text = String::from_utf8_lossy(&output.stdout);
    match text.lines().map(str::trim).rfind(|line| !line.is_empty()) {
        Some(reason) => bail!("{reason}"),
        None => bail!("WinGet stopped with {}.", output.status),
    }
}
