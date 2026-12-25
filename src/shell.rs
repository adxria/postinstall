//! Small helpers around the Windows shell.

use anyhow::{Result, ensure};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{
    GetShellWindow, HWND_BROADCAST, IDYES, MB_ICONERROR, MB_ICONWARNING, MB_YESNO, MESSAGEBOX_RESULT,
    MESSAGEBOX_STYLE, MessageBoxW, SMTO_ABORTIFHUNG, SW_SHOWNORMAL, SendMessageTimeoutW,
    WM_SETTINGCHANGE,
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

/// The primary screen without the taskbar in physical pixels, and its current scale factor.
pub fn work_area() -> (RECT, f32) {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dpi, mut dpi_y) = (96, 96);
    // SAFETY: the structure and both numbers are live and writable. There is always a primary screen.
    unsafe {
        let screen = MonitorFromPoint(Default::default(), MONITOR_DEFAULTTOPRIMARY);
        let _ = GetMonitorInfoW(screen, &mut info);
        let _ = GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
    }
    (info.rcWork, dpi as f32 / 96.0)
}

pub fn error_box(message: &str) {
    message_box(message, MB_ICONERROR);
}

pub fn confirm(question: &str) -> bool {
    message_box(question, MB_ICONWARNING | MB_YESNO) == IDYES
}

fn message_box(message: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    // SAFETY: both strings outlive the call.
    unsafe { MessageBoxW(None, &HSTRING::from(message), w!("postinstall"), style) }
}
