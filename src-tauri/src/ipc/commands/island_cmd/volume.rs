use crate::error::AppError;
use windows::Win32::{
    Media::Audio::{
        eMultimedia, eRender, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator,
        MMDeviceEnumerator,
    },
    System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
    },
};

fn level(current: f32, steps: i8) -> f32 {
    (current + f32::from(steps) * 0.02).clamp(0., 1.)
}

// Run on a blocking worker. Resolve the default endpoint on each gesture
// so a plugged-in headset takes effect without a background device watcher.
pub(super) fn adjust(steps: i8) -> Result<(u8, bool), AppError> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let _com = Apartment;
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let endpoint: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
        if steps == 0 {
            endpoint.SetMute(!endpoint.GetMute()?.as_bool(), std::ptr::null())?;
        } else {
            endpoint.SetMasterVolumeLevelScalar(
                level(endpoint.GetMasterVolumeLevelScalar()?, steps),
                std::ptr::null(),
            )?;
        }
        Ok((
            (endpoint.GetMasterVolumeLevelScalar()? * 100.).round() as u8,
            endpoint.GetMute()?.as_bool(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_is_two_percent_per_notch_and_bounded() {
        assert_eq!(level(0.99, 1), 1.);
        assert_eq!(level(0.02, -3), 0.);
        assert!((level(0.42, 3) - 0.48).abs() < 0.0001);
    }
}
