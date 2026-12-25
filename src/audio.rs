//! "On" means no app may take exclusive control of a microphone, so none can change its format or
//! lock others out. It is the checkbox under Sound > Recording > Properties > Advanced.
//!
//! Reading goes through the documented device API. Writing uses the interface the Sound control
//! panel itself uses. It is undocumented, but unchanged since Windows 7 and needs no elevation.

use anyhow::{Result, ensure};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::*;
use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, PCWSTR, interface};

const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const ALLOW_EXCLUSIVE: PROPERTYKEY = exclusive_mode_key(3);
const EXCLUSIVE_PRIORITY: PROPERTYKEY = exclusive_mode_key(4);

const fn exclusive_mode_key(pid: u32) -> PROPERTYKEY {
    PROPERTYKEY {
        fmtid: GUID::from_u128(0xb3f8fa53_0004_438e_9003_51a46e139bfc),
        pid,
    }
}

/// Only `set_property_value` is called. The others hold its place in the vtable.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    unsafe fn get_mix_format(&self) -> HRESULT;
    unsafe fn get_device_format(&self) -> HRESULT;
    unsafe fn reset_device_format(&self) -> HRESULT;
    unsafe fn set_device_format(&self) -> HRESULT;
    unsafe fn get_processing_period(&self) -> HRESULT;
    unsafe fn set_processing_period(&self) -> HRESULT;
    unsafe fn get_share_mode(&self) -> HRESULT;
    unsafe fn set_share_mode(&self) -> HRESULT;
    unsafe fn get_property_value(&self) -> HRESULT;
    unsafe fn set_property_value(
        &self,
        device: PCWSTR,
        effects_store: i32,
        key: *const PROPERTYKEY,
        value: *const PROPVARIANT,
    ) -> HRESULT;
}

fn microphones() -> Result<Vec<IMMDevice>> {
    // SAFETY: plain COM calls. Initializing twice on a thread is harmless.
    let devices = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let found = enumerator.EnumAudioEndpoints(
            eCapture,
            DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0),
        )?;
        (0..found.GetCount()?)
            .map(|index| found.Item(index))
            .collect::<windows::core::Result<Vec<_>>>()?
    };
    ensure!(
        !devices.is_empty(),
        "No microphone found. Connect it and open postinstall again."
    );
    Ok(devices)
}

pub fn is_on() -> Result<bool> {
    for device in microphones()? {
        // SAFETY: the store and the value outlive the calls that read them.
        let allowed = unsafe {
            device
                .OpenPropertyStore(STGM_READ)?
                .GetValue(&ALLOW_EXCLUSIVE)?
        };
        // Windows allows exclusive control until somebody writes this property.
        if u32::try_from(&allowed).unwrap_or(1) != 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

pub fn set(enable: bool) -> Result<()> {
    let microphones = microphones()?;
    let allowed = PROPVARIANT::from(u32::from(!enable));
    // SAFETY: the declaration above matches the system's vtable, and GetId returns a string that
    // stays valid until it is freed.
    unsafe {
        let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
        // One microphone that refuses must not keep the others from being changed.
        let mut result = Ok(());
        for device in microphones {
            let id = device.GetId()?;
            for key in [ALLOW_EXCLUSIVE, EXCLUSIVE_PRIORITY] {
                let set = policy.set_property_value(PCWSTR(id.0), 0, &key, &allowed);
                result = result.and(set.ok());
            }
            CoTaskMemFree(Some(id.0.cast()));
        }
        Ok(result?)
    }
}
