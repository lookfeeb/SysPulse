//! One short-lived WASAPI loopback reader shared by all visible islands.
//! Only eight band magnitudes cross IPC. No audio is stored or forwarded.
use parking_lot::Mutex;
use std::{
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::{Result, GUID},
    Win32::{Media::Audio::*, System::Com::*},
};

#[derive(Default)]
struct State {
    last_request: Option<Instant>,
    bands: Option<[u8; 8]>,
    running: bool,
    failed: Option<Instant>,
}
static STATE: std::sync::OnceLock<Mutex<State>> = std::sync::OnceLock::new();
fn state() -> &'static Mutex<State> {
    STATE.get_or_init(Default::default)
}

pub(super) fn sample() -> Option<Vec<u8>> {
    let mut s = state().lock();
    if s.failed
        .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
    {
        return None;
    }
    s.last_request = Some(Instant::now());
    if !s.running {
        s.running = thread::Builder::new()
            .name("island-spectrum".into())
            .spawn(|| {
                let result = unsafe { capture() };
                let mut s = state().lock();
                s.running = false;
                s.bands = None;
                if result.is_err() {
                    s.failed = Some(Instant::now());
                }
            })
            .is_ok();
    }
    s.bands.map(|b| b.to_vec())
}

// Goertzel filters over a Hann window. Frequencies are spaced by octaves.
const N: usize = 2048;
fn analyze(samples: &[f32; N], rate: f32) -> [u8; 8] {
    let mut window = [0.; N];
    for (i, value) in samples.iter().enumerate() {
        window[i] = value * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos());
    }
    [63., 125., 250., 500., 1000., 2000., 4000., 8000.].map(|hz| {
        if hz >= rate * 0.5 {
            return 0;
        }
        let c = 2. * (std::f32::consts::TAU * hz / rate).cos();
        let (mut a, mut b) = (0., 0.);
        for &x in &window {
            (a, b) = (x + c * a - b, a);
        }
        let power = (a * a + b * b - c * a * b).max(1e-6) / (N as f32 / 4.).powi(2);
        ((10. * power.log10() + 72.) * 100. / 72.).clamp(0., 100.) as u8
    })
}

unsafe fn capture() -> Result<()> {
    struct Com;
    impl Drop for Com {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    let _com = Com;
    let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
    let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
    let format = client.GetMixFormat()?;
    let fmt = *format;
    let float = fmt.wFormatTag == 3
        || (fmt.wFormatTag == 0xfffe && fmt.cbSize >= 22 && {
            let subtype = (*format.cast::<WAVEFORMATEXTENSIBLE>()).SubFormat;
            subtype == GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71)
        });
    let init = client.Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK,
        2_000_000,
        0,
        format,
        None,
    );
    CoTaskMemFree(Some(format.cast()));
    init?;
    let channels = usize::from(fmt.nChannels);
    if !float
        || fmt.wBitsPerSample != 32
        || channels == 0
        || channels * 4 != usize::from(fmt.nBlockAlign)
    {
        return Err(windows::Win32::Foundation::E_NOTIMPL.into());
    }
    let reader: IAudioCaptureClient = client.GetService()?;
    let mut samples = [0.; N];
    client.Start()?;
    let mut check_device = Instant::now();
    while state()
        .lock()
        .last_request
        .is_some_and(|at| at.elapsed() < Duration::from_millis(450))
    {
        thread::sleep(Duration::from_millis(60));
        if check_device.elapsed() > Duration::from_secs(3) {
            let current = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            if endpoint_id(&device)? != endpoint_id(&current)? {
                break;
            }
            check_device = Instant::now();
        }
        let mut seen = false;
        for _ in 0..32 {
            if reader.GetNextPacketSize()? == 0 {
                break;
            }
            let (mut data, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
            reader.GetBuffer(&mut data, &mut count, &mut flags, None, None)?;
            let len = (count as usize).min(N);
            samples.copy_within(len.., 0);
            let tail = &mut samples[N - len..];
            if data.is_null() || flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                tail.fill(0.);
            } else {
                let ptr = data.cast::<f32>().add((count as usize - len) * channels);
                for (i, out) in tail.iter_mut().enumerate() {
                    *out = ptr.add(i * channels).read_unaligned();
                    if channels > 1 {
                        *out = (*out + ptr.add(i * channels + 1).read_unaligned()) * 0.5;
                    }
                }
            }
            reader.ReleaseBuffer(count)?;
            seen = true;
        }
        if !seen {
            samples.fill(0.);
        }
        let bands = analyze(&samples, fmt.nSamplesPerSec as f32);
        state().lock().bands = Some(bands);
    }
    client.Stop()
}

unsafe fn endpoint_id(device: &IMMDevice) -> Result<String> {
    let id = device.GetId()?;
    let value = id.to_string();
    CoTaskMemFree(Some(id.0.cast()));
    Ok(value?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filters_separate_a_tone_from_silence() {
        assert_eq!(analyze(&[0.; N], 48000.), [0; 8]);
        let tone = std::array::from_fn(|i| (i as f32 * std::f32::consts::TAU / 48.).sin());
        let levels = analyze(&tone, 48000.);
        assert!(levels[4] >= 98 && levels[2] < 15 && levels[7] < 15);
    }
}
