//! Small helpers around the Windows shell.

use anyhow::{Result, ensure};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, RECT, WPARAM};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{
    GetShellWindow, HWND_BROADCAST, MB_ICONERROR, MessageBoxW, SMTO_ABORTIFHUNG, SPI_GETWORKAREA,
    SW_SHOWNORMAL, SendMessageTimeoutW, SystemParametersInfoW, WM_SETTINGCHANGE,
};
use windows::core::{HSTRING, PCWSTR, w};

pub fn windows_dir() -> PathBuf {
    std::env::var_os("SystemRoot").map_or_else(|| r"C:\Windows".into(), PathBuf::from)
}

/// A command from System32 that runs without flashing a console window.
pub fn system_command(program: &str) -> Command {
    hidden(windows_dir().join("System32").join(program))
}

pub fn hidden(program: PathBuf) -> Command {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

/// Opens a Settings page (`ms-settings:...`) or a System32 program with optional arguments.
pub fn open(target: &str) -> Result<()> {
    let (file, arguments) = if target.starts_with("ms-settings:") {
        (HSTRING::from(target), "")
    } else {
        let (program, arguments) = target.split_once(' ').unwrap_or((target, ""));
        let path = windows_dir().join("System32").join(program);
        (HSTRING::from(path.as_path()), arguments)
    };
    // SAFETY: both strings outlive the call.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &file,
            &HSTRING::from(arguments),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute reports success as any value above 32.
    ensure!(result.0 as usize > 32, "Windows could not open {target}.");
    Ok(())
}

/// Tells the taskbar, File Explorer and open apps to read their settings again.
pub fn announce_changes() {
    for area in [w!("ImmersiveColorSet"), w!("TraySettings")] {
        // SAFETY: the strings are static, and the timeout keeps a hung app from blocking us.
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(area.0 as isize),
                SMTO_ABORTIFHUNG,
                500,
                None,
            )
        };
    }
    // SAFETY: this event takes no item pointers.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

/// Restarts the taskbar and desktop. Windows normally brings Explorer back by itself.
pub fn restart_explorer() -> Result<()> {
    system_command("taskkill.exe")
        .args(["/f", "/im", "explorer.exe"])
        .status()?;
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(250));
        // SAFETY: no arguments and no preconditions.
        if !unsafe { GetShellWindow() }.is_invalid() {
            return Ok(());
        }
    }
    Command::new(windows_dir().join("explorer.exe")).spawn()?;
    Ok(())
}

/// The primary screen without the taskbar in physical pixels, and its scale factor.
pub fn work_area() -> (RECT, f32) {
    let mut area = RECT::default();
    // SAFETY: this action writes one RECT. On failure the area stays empty.
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&raw mut area).cast()),
            Default::default(),
        )
    };
    // SAFETY: no arguments and no preconditions.
    let dpi = unsafe { GetDpiForSystem() };
    (area, dpi as f32 / 96.0)
}

pub fn error_box(message: &str) {
    // SAFETY: both strings outlive the call.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(message),
            w!("postinstall"),
            MB_ICONERROR,
        )
    };
}
