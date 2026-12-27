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
