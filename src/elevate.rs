//! Applies administrator tweaks from a short-lived elevated copy of this program.
//!
//! The window itself stays unelevated. The helper only accepts tweak ids from the catalog, and the
//! window reads the settings back afterwards, so an exit code is all it has to report.

use crate::catalog::{TWEAKS, Tweak};
use crate::setting::USER_SID;
use anyhow::{Result, bail};
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::process::ExitCode;
use windows::Win32::Foundation::{ERROR_CANCELLED, HANDLE, HLOCAL, LocalFree, WAIT_OBJECT_0};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, INFINITE, OpenProcessToken, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    IsUserAnAdmin, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::core::{HRESULT, HSTRING, PCWSTR, PWSTR, w};

pub const FLAG: &str = "--elevated";

/// Turns administrator tweaks on or off, asking for approval once for all of them.
pub fn set(tweaks: &[&Tweak], enable: bool) -> Result<()> {
    // SAFETY: no arguments and no preconditions.
    if unsafe { IsUserAnAdmin() }.as_bool() {
        return set_all(tweaks.iter().copied(), enable);
    }
    let ids: Vec<_> = tweaks.iter().map(|tweak| tweak.id).collect();
    let switch = if enable { "on" } else { "off" };
    match run(&format!(
        "{FLAG} {} {switch} {}",
        user_sid()?,
        ids.join(" ")
    ))? {
        0 => Ok(()),
        code => Err(windows::core::Error::from_hresult(HRESULT(code as i32)).into()),
    }
}

/// The elevated side: `<user sid> <on|off> <tweak id>...`
pub fn serve(args: &[String]) -> ExitCode {
    let result = (|| {
        let [sid, switch, ids @ ..] = args else {
            bail!("missing arguments");
        };
        USER_SID.set(sid.clone()).expect("set only here");
        let tweaks = TWEAKS
            .iter()
            .filter(|tweak| ids.iter().any(|id| id == tweak.id));
        set_all(tweaks, switch == "on")
    })();
    let Err(error) = result else {
        return ExitCode::SUCCESS;
    };
    let code = error
        .downcast_ref::<windows::core::Error>()
        .map_or(1, |error| error.code().0);
    // ExitCode only carries a byte, and the window wants to show the real error.
    std::process::exit(code)
}

/// Tries every tweak even if one fails, and returns the first error.
fn set_all<'a>(tweaks: impl Iterator<Item = &'a Tweak>, enable: bool) -> Result<()> {
    let results: Vec<_> = tweaks.map(|tweak| tweak.set(enable)).collect();
    results.into_iter().collect()
}

fn run(arguments: &str) -> Result<u32> {
    let program = HSTRING::from(std::env::current_exe()?.as_path());
    let arguments = HSTRING::from(arguments);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(program.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        ..Default::default()
    };
    // SAFETY: the strings outlive the call, and on success we own the returned process handle.
    unsafe {
        if let Err(error) = ShellExecuteExW(&mut info) {
            if error.code() == ERROR_CANCELLED.to_hresult() {
                bail!("This needs administrator approval.");
            }
            return Err(error.into());
        }
        let _process = OwnedHandle::from_raw_handle(info.hProcess.0);
        if WaitForSingleObject(info.hProcess, INFINITE) != WAIT_OBJECT_0 {
            return Err(windows::core::Error::from_thread().into());
        }
        let mut code = 0;
        GetExitCodeProcess(info.hProcess, &mut code)?;
        Ok(code)
    }
}

fn user_sid() -> Result<String> {
    // SAFETY: the buffer is aligned for TOKEN_USER and large enough for any SID, and every
    // allocation is released once.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let _token = OwnedHandle::from_raw_handle(token.0);
        let mut buffer = [0u64; 16];
        let size = size_of_val(&buffer) as u32;
        GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            size,
            &mut 0,
        )?;
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text)?;
        let sid = text.to_string();
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(sid?)
    }
}
