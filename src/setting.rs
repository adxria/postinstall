//! One Windows setting that can be read, turned on, and put back to the Windows default.

use anyhow::{Context, Result};
use std::ffi::c_void;
use std::sync::OnceLock;
use windows::Win32::UI::Accessibility::{SKF_HOTKEYACTIVE, STICKYKEYS};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE, USERS};

/// The account to configure when this process runs elevated, possibly as another administrator.
pub static USER_SID: OnceLock<String> = OnceLock::new();

pub enum Setting {
    /// A missing value counts as `off`, which is always the Windows default.
    Dword {
        hive: Hive,
        key: &'static str,
        name: &'static str,
        on: u32,
        off: u32,
    },
    Text {
        key: &'static str,
        name: &'static str,
        on: &'static str,
        off: &'static str,
    },
    /// A number behind `SystemParametersInfo`, which applies and saves it at once.
    System {
        get: SYSTEM_PARAMETERS_INFO_ACTION,
        set: SYSTEM_PARAMETERS_INFO_ACTION,
        pass: Pass,
        on: u32,
        off: u32,
    },
    Custom {
        is_on: fn() -> Result<bool>,
        set: fn(bool) -> Result<()>,
    },
}

#[derive(Clone, Copy, PartialEq)]
pub enum Hive {
    User,
    Machine,
}

/// Which `SystemParametersInfo` parameter a setter reads its number from.
#[derive(Clone, Copy)]
pub enum Pass {
    UiParam,
    Pointer,
}

impl Setting {
    pub fn is_on(&self) -> Result<bool> {
        Ok(match *self {
            Self::Dword {
                hive,
                key,
                name,
                on,
                off,
            } => read(hive, key, |key| key.get_u32(name)).unwrap_or(off) == on,
            Self::Text { key, name, on, off } => {
                read(Hive::User, key, |key| key.get_string(name)).unwrap_or(off.into()) == on
            }
            Self::System { get, on, .. } => {
                let mut value = 0u32;
                system_parameters(get, 0, &mut value)?;
                value == on
            }
            Self::Custom { is_on, .. } => is_on()?,
        })
    }

    pub fn set(&self, enable: bool) -> Result<()> {
        match *self {
            Self::Dword {
                hive,
                key,
                name,
                on,
                off,
            } => create(hive, key)?
                .set_u32(name, if enable { on } else { off })
                .with_context(|| format!("Could not write {name}"))?,
            Self::Text { key, name, on, off } => create(Hive::User, key)?
                .set_string(name, if enable { on } else { off })
                .with_context(|| format!("Could not write {name}"))?,
            Self::System {
                set, pass, on, off, ..
            } => {
                let value = if enable { on } else { off };
                match pass {
                    Pass::UiParam => save_parameters(set, value, std::ptr::null_mut())?,
                    Pass::Pointer => {
                        save_parameters(set, 0, std::ptr::without_provenance_mut(value as usize))?
                    }
                }
            }
            Self::Custom { set, .. } => set(enable)?,
        }
        Ok(())
    }
}

fn locate(hive: Hive, key: &str) -> (&'static Key, String) {
    match (hive, USER_SID.get()) {
        (Hive::Machine, _) => (LOCAL_MACHINE, key.into()),
        (Hive::User, None) => (CURRENT_USER, key.into()),
        (Hive::User, Some(sid)) => (USERS, format!(r"{sid}\{key}")),
    }
}

fn read<T>(
    hive: Hive,
    key: &str,
    get: impl FnOnce(&Key) -> windows_registry::Result<T>,
) -> Option<T> {
    let (root, path) = locate(hive, key);
    get(&root.open(path).ok()?).ok()
}

fn create(hive: Hive, key: &str) -> Result<Key> {
    let (root, path) = locate(hive, key);
    root.create(path)
        .with_context(|| format!("Could not open {key}"))
}

/// Calls a getter that fills in `value`.
fn system_parameters<T>(
    action: SYSTEM_PARAMETERS_INFO_ACTION,
    size: u32,
    value: &mut T,
) -> windows::core::Result<()> {
    let value: *mut T = value;
    // SAFETY: every caller pairs the action with the type that action writes.
    unsafe { SystemParametersInfoW(action, size, Some(value.cast()), Default::default()) }
}

/// Calls a setter, saves the value to the user's profile and tells running apps about it.
fn save_parameters(
    action: SYSTEM_PARAMETERS_INFO_ACTION,
    number: u32,
    pointer: *mut c_void,
) -> windows::core::Result<()> {
    // SAFETY: every caller passes the number or the live structure that the action reads.
    unsafe {
        SystemParametersInfoW(
            action,
            number,
            Some(pointer),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    }
}

/// The classic context menu is on while this empty registration hides the new menu's handler.
pub mod classic_menu {
    use super::*;

    const HANDLER: &str = r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}";

    pub fn is_on() -> Result<bool> {
        let server = format!(r"{HANDLER}\InprocServer32");
        Ok(read(Hive::User, &server, |key| key.get_string("")).is_some_and(|dll| dll.is_empty()))
    }

    pub fn set(enable: bool) -> Result<()> {
        if enable {
            create(Hive::User, &format!(r"{HANDLER}\InprocServer32"))?.set_string("", "")?;
        } else if CURRENT_USER.open(HANDLER).is_ok() {
            CURRENT_USER.remove_tree(HANDLER)?;
        }
        Ok(())
    }
}

/// "On" means no mouse acceleration. The pointer speed is a separate setting and stays as it is.
pub mod raw_mouse {
    use super::*;

    fn get() -> Result<[i32; 3]> {
        let mut mouse = [0; 3];
        system_parameters(SPI_GETMOUSE, 0, &mut mouse)?;
        Ok(mouse)
    }

    pub fn is_on() -> Result<bool> {
        Ok(get()?[2] == 0)
    }

    pub fn set(enable: bool) -> Result<()> {
        let mut mouse = get()?;
        mouse[2] = (!enable).into();
        Ok(save_parameters(
            SPI_SETMOUSE,
            0,
            mouse.as_mut_ptr().cast(),
        )?)
    }
}

/// "On" means pressing Shift five times does nothing. Sticky Keys itself is left alone.
pub mod no_sticky_shortcut {
    use super::*;

    const SIZE: u32 = size_of::<STICKYKEYS>() as u32;

    fn get() -> Result<STICKYKEYS> {
        let mut keys = STICKYKEYS {
            cbSize: SIZE,
            ..Default::default()
        };
        system_parameters(SPI_GETSTICKYKEYS, SIZE, &mut keys)?;
        Ok(keys)
    }

    pub fn is_on() -> Result<bool> {
        Ok(!get()?.dwFlags.contains(SKF_HOTKEYACTIVE))
    }

    pub fn set(enable: bool) -> Result<()> {
        let mut keys = get()?;
        if enable {
            keys.dwFlags &= !SKF_HOTKEYACTIVE;
        } else {
            keys.dwFlags |= SKF_HOTKEYACTIVE;
        }
        Ok(save_parameters(
            SPI_SETSTICKYKEYS,
            SIZE,
            (&raw mut keys).cast(),
        )?)
    }
}

/// "On" means windows minimize and maximize without animation.
pub mod no_minimize_animation {
    use super::*;

    const SIZE: u32 = size_of::<ANIMATIONINFO>() as u32;

    pub fn is_on() -> Result<bool> {
        let mut info = ANIMATIONINFO {
            cbSize: SIZE,
            iMinAnimate: 0,
        };
        system_parameters(SPI_GETANIMATION, SIZE, &mut info)?;
        Ok(info.iMinAnimate == 0)
    }

    pub fn set(enable: bool) -> Result<()> {
        let mut info = ANIMATIONINFO {
            cbSize: SIZE,
            iMinAnimate: (!enable).into(),
        };
        Ok(save_parameters(
            SPI_SETANIMATION,
            SIZE,
            (&raw mut info).cast(),
        )?)
    }
}

/// Swaps the stock light wallpaper for the stock dark one. Any other wallpaper is left alone.
pub mod dark_wallpaper {
    use super::*;

    const LIGHT: &str = r"\Web\Wallpaper\Windows\img0.jpg";
    const DARK: &str = r"\Web\Wallpaper\Windows\img19.jpg";

    fn current() -> Result<String> {
        let mut path = [0u16; 260];
        system_parameters(SPI_GETDESKWALLPAPER, path.len() as u32, &mut path)?;
        let length = path.iter().position(|&unit| unit == 0).unwrap_or(0);
        Ok(String::from_utf16_lossy(&path[..length]))
    }

    fn is_stock(path: &str, stock: &str) -> bool {
        path.to_lowercase().ends_with(&stock.to_lowercase())
    }

    pub fn is_on() -> Result<bool> {
        Ok(!is_stock(&current()?, LIGHT))
    }

    pub fn set(enable: bool) -> Result<()> {
        let (from, to) = if enable { (LIGHT, DARK) } else { (DARK, LIGHT) };
        if is_stock(&current()?, from) {
            let mut path: Vec<u16> = format!("{}{to}\0", crate::shell::windows_dir().display())
                .encode_utf16()
                .collect();
            save_parameters(SPI_SETDESKWALLPAPER, 0, path.as_mut_ptr().cast())?;
        }
        Ok(())
    }
}
