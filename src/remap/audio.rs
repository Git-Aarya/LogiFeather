use windows::Win32::{
    Media::Audio::{Endpoints::IAudioEndpointVolume, *},
    System::Com::*,
};

pub fn toggle_default_mic_mute() -> Result<bool, String> {
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if init.is_err() && init != windows::Win32::Foundation::RPC_E_CHANGED_MODE {
            return Err(init.message().to_string());
        }
        let result = (|| -> windows::core::Result<bool> {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let mic = devices
                .GetDefaultAudioEndpoint(eCapture, eCommunications)
                .or_else(|_| devices.GetDefaultAudioEndpoint(eCapture, eConsole))?;
            let volume: IAudioEndpointVolume = mic.Activate(CLSCTX_ALL, None)?;
            let muted = !volume.GetMute()?.as_bool();
            volume.SetMute(muted, std::ptr::null())?;
            Ok(muted)
        })();
        if init.is_ok() {
            CoUninitialize();
        }
        result.map_err(|err| err.to_string())
    }
}

use crate::types::SystemControlAction;
use windows::core::{IUnknown_Vtbl, Interface, GUID, HRESULT, PCWSTR};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

pub(super) fn playback(action: SystemControlAction) -> windows::core::Result<()> {
    use SystemControlAction::*;
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let endpoint = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
            if let VolumeSet(value) = action {
                let volume: IAudioEndpointVolume = endpoint.Activate(CLSCTX_ALL, None)?;
                return volume
                    .SetMasterVolumeLevelScalar(value.min(100) as f32 / 100., std::ptr::null());
            }
            if action == SwitchAudioOutput {
                return cycle(&devices, &endpoint);
            }
            let mut pid = 0;
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
            let manager: IAudioSessionManager2 = endpoint.Activate(CLSCTX_ALL, None)?;
            let sessions = manager.GetSessionEnumerator()?;
            let mut found = false;
            for i in 0..sessions.GetCount()? {
                let session: IAudioSessionControl2 = sessions.GetSession(i)?.cast()?;
                if pid == 0 || session.GetProcessId()? != pid {
                    continue;
                }
                let volume: ISimpleAudioVolume = session.cast()?;
                if action == AppVolumeMute {
                    volume.SetMute(!volume.GetMute()?.as_bool(), std::ptr::null())?;
                } else {
                    let delta = if action == AppVolumeUp { 0.05 } else { -0.05 };
                    volume.SetMasterVolume(
                        (volume.GetMasterVolume()? + delta).clamp(0., 1.),
                        std::ptr::null(),
                    )?;
                }
                found = true;
            }
            if !found {
                return Err(windows::Win32::Foundation::E_FAIL.into());
            }
            Ok(())
        })();
        if init.is_ok() {
            CoUninitialize()
        }
        result
    }
}

// Windows exposes endpoint enumeration publicly, but only the optional
// policy COM interface sets the default. Bind only its specific IID.
#[repr(transparent)]
#[derive(Clone)]
struct PolicyConfig(windows::core::IUnknown);
unsafe impl Interface for PolicyConfig {
    type Vtable = PolicyVtable;
    const IID: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
}
#[repr(C)]
struct PolicyVtable {
    base: IUnknown_Vtbl,
    format_period_mode_and_properties: [usize; 10],
    set_default: unsafe extern "system" fn(*mut std::ffi::c_void, PCWSTR, ERole) -> HRESULT,
}
unsafe fn endpoint_id(device: &IMMDevice) -> windows::core::Result<windows::core::HSTRING> {
    let id = device.GetId()?;
    let value = windows::core::HSTRING::from_wide(id.as_wide());
    CoTaskMemFree(Some(id.0.cast()));
    value
}
unsafe fn cycle(devices: &IMMDeviceEnumerator, current: &IMMDevice) -> windows::core::Result<()> {
    let all = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
    let n = all.GetCount()?;
    if n < 2 {
        return Err(windows::Win32::Foundation::E_FAIL.into());
    }
    let id = endpoint_id(current)?;
    let mut index = 0;
    for i in 0..n {
        if endpoint_id(&all.Item(i)?)? == id {
            index = (i + 1) % n;
            break;
        }
    }
    let next = endpoint_id(&all.Item(index)?)?;
    let policy: PolicyConfig = CoCreateInstance(
        &GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9),
        None,
        CLSCTX_ALL,
    )?;
    for role in [eConsole, eMultimedia] {
        (policy.vtable().set_default)(policy.as_raw(), PCWSTR(next.as_ptr()), role).ok()?;
    }
    Ok(())
}
