//! Does the administrator's part of the work in a short-lived elevated copy of this program.
//!
//! The window itself stays unelevated. The helper only knows the two jobs below, and the window checks
//! the outcome itself afterwards, so an exit code is all the helper has to report.

use crate::catalog::{TWEAKS, Tweak};
use crate::setting::USER_SID;
use crate::winget;
use anyhow::{Result, anyhow, bail};
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::process::ExitCode;
use windows::Win32::Foundation::{
    E_FAIL, ERROR_CANCELLED, HANDLE, HLOCAL, LocalFree, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    IsUserAnAdmin, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::core::{HRESULT, HSTRING, PCWSTR, PWSTR, w};

pub const FLAG: &str = "--elevated";

const TWEAKS_JOB: &str = "tweaks";
const WINGET_JOB: &str = "winget";

/// Turns administrator tweaks on or off, asking for approval once for all of them.
pub fn set(tweaks: &[&Tweak], enable: bool) -> Result<()> {
    if is_elevated() {
        return set_all(tweaks.iter().copied(), enable);
    }
    let ids: Vec<_> = tweaks.iter().map(|tweak| tweak.id).collect();
    let switch = if enable { "on" } else { "off" };
    let sid = user_sid()?;
    let job = format!("{TWEAKS_JOB} {sid} {switch} {}", ids.join(" "));
    run(&job, || ())
}

/// Downloads WinGet and adds it to Windows. Calls `meanwhile` regularly until that is done.
pub fn provision_winget(meanwhile: impl Fn()) -> Result<()> {
    if is_elevated() {
        return winget::provision();
    }
    run(WINGET_JOB, meanwhile)
}

/// The elevated side. The arguments are the ones built above.
pub fn serve(args: &[String]) -> ExitCode {
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        [TWEAKS_JOB, sid, switch, ref ids @ ..] => {
            USER_SID.set(sid.into()).expect("set only here");
            let tweaks = TWEAKS.iter().filter(|tweak| ids.contains(&tweak.id));
            set_all(tweaks, switch == "on")
        }
        [WINGET_JOB] => winget::provision(),
        _ => Err(anyhow!("unknown job")),
    };
    let Err(error) = result else {
        return ExitCode::SUCCESS;
    };
    let code = error
        .downcast_ref::<windows::core::Error>()
        .map_or(E_FAIL.0, |error| error.code().0);
    // ExitCode only carries a byte, and the window wants to show the real error.
    std::process::exit(code)
}

/// Tries every tweak even if one fails, and returns the first error.
fn set_all<'a>(tweaks: impl Iterator<Item = &'a Tweak>, enable: bool) -> Result<()> {
    tweaks
        .map(|tweak| tweak.set(enable))
        .fold(Ok(()), Result::and)
}

fn is_elevated() -> bool {
    // SAFETY: no arguments and no preconditions.
    unsafe { IsUserAnAdmin() }.as_bool()
}

fn run(job: &str, meanwhile: impl Fn()) -> Result<()> {
    let program = HSTRING::from(std::env::current_exe()?.as_path());
    let arguments = HSTRING::from(format!("{FLAG} {job}"));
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
        loop {
            match WaitForSingleObject(info.hProcess, 250) {
                WAIT_OBJECT_0 => break,
                WAIT_TIMEOUT => meanwhile(),
                _ => return Err(windows::core::Error::from_thread().into()),
            }
        }
        let mut code = 0;
        GetExitCodeProcess(info.hProcess, &mut code)?;
        Ok(HRESULT::from_win32(code).ok()?)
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
