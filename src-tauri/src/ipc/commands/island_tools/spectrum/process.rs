//! Resolve only active Windows media sessions, never a PID supplied by the webview.
use super::*;
use windows::{
    core::{Interface, PROPVARIANT, PWSTR},
    Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Win32::{
        Foundation::{CloseHandle, E_FAIL},
        Storage::Packaging::Appx::GetApplicationUserModelId,
        System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

unsafe fn app_id(pid: u32) -> Option<String> {
    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let mut id = [0u16; 256];
    let mut size = id.len() as u32;
    let result = GetApplicationUserModelId(handle, &mut size, PWSTR(id.as_mut_ptr()));
    let _ = CloseHandle(handle);
    result.ok().ok()?;
    Some(String::from_utf16_lossy(
        &id[..size.saturating_sub(1) as usize],
    ))
}

fn matches_exe(source: &str, exe: &str) -> bool {
    let name = exe.to_ascii_lowercase();
    let id = source.to_ascii_lowercase();
    let file = id.rsplit(['\\', '/']).next().unwrap_or_default();
    !file.is_empty()
        && (file == name
            || name.strip_suffix(".exe") == Some(file)
            || matches!(
                (file, name.as_str()),
                (
                    "microsoft.microsoftedge.stable_8wekyb3d8bbwe!app",
                    "msedge.exe"
                )
            ))
}

fn playing_id(source: &str) -> Result<String> {
    let manager = Manager::RequestAsync()?.get()?;
    let (ids, sessions) = super::super::media::session_list(&manager)?;
    let index = ids.iter().position(|id| id == source).ok_or(E_FAIL)?;
    let session = &sessions[index];
    if session.GetPlaybackInfo()?.PlaybackStatus()? != Status::Playing {
        return Err(E_FAIL.into());
    }
    Ok(session.SourceAppUserModelId()?.to_string())
}

pub(super) unsafe fn resolve(devices: &IMMDeviceEnumerator, source: &str) -> Result<u32> {
    let id = playing_id(source)?;
    let endpoints = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
    let mut found = None;
    for i in 0..endpoints.GetCount()? {
        let endpoint = endpoints.Item(i)?;
        let manager: IAudioSessionManager2 = endpoint.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;
        for j in 0..sessions.GetCount()? {
            let session = sessions.GetSession(j)?;
            if session.GetState()? != AudioSessionStateActive {
                continue;
            }
            let pid = session.cast::<IAudioSessionControl2>()?.GetProcessId()?;
            if pid == 0 || Some(pid) == found {
                continue;
            }
            if app_id(pid).is_some_and(|v| v.eq_ignore_ascii_case(&id))
                || super::super::process_name(pid).is_some_and(|exe| matches_exe(&id, &exe))
            {
                if found.is_some() {
                    return Err(E_FAIL.into());
                }
                found = Some(pid);
            }
        }
    }
    found.ok_or_else(|| E_FAIL.into())
}

#[windows::core::implement(IActivateAudioInterfaceCompletionHandler)]
struct Ready(std::sync::mpsc::SyncSender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Ready_Impl {
    fn ActivateCompleted(&self, _: Option<&IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        let _ = self.0.try_send(());
        Ok(())
    }
}

pub(super) unsafe fn activate(pid: u32) -> Result<IAudioClient> {
    let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: pid,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    // VT_BLOB borrows the activation parameters. PropVariantClear must never
    // free this stack buffer. ActivateAudioInterfaceAsync copies its input.
    let mut raw: windows_core::imp::PROPVARIANT = std::mem::zeroed();
    raw.Anonymous.Anonymous.vt = 65;
    raw.Anonymous.Anonymous.Anonymous.blob = windows_core::imp::BLOB {
        cbSize: std::mem::size_of_val(&params) as u32,
        pBlobData: std::ptr::addr_of_mut!(params).cast(),
    };
    let variant = std::mem::ManuallyDrop::new(PROPVARIANT::from_raw(raw));
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let handler: IActivateAudioInterfaceCompletionHandler = Ready(tx).into();
    let op = ActivateAudioInterfaceAsync(
        VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
        &IAudioClient::IID,
        Some(&*variant),
        &handler,
    )?;
    rx.recv_timeout(Duration::from_secs(3))
        .map_err(|_| E_FAIL)?;
    let mut hr = windows::core::HRESULT::default();
    let mut result = None;
    op.GetActivateResult(&mut hr, &mut result)?;
    hr.ok()?;
    let client: IAudioClient = result.ok_or(E_FAIL)?.cast()?;
    // Process loopback has no endpoint mix format. Request stereo float PCM.
    let format = WAVEFORMATEX {
        wFormatTag: 3,
        nChannels: 2,
        nSamplesPerSec: 48000,
        nAvgBytesPerSec: 384000,
        nBlockAlign: 8,
        wBitsPerSample: 32,
        cbSize: 0,
    };
    client.Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
        2_000_000,
        0,
        &format,
        None,
    )?;
    Ok(client)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn match_only_exact_player_names() {
        assert!(matches_exe("Chrome", "chrome.exe"));
        assert!(matches_exe(r"C:\Music\Player.EXE", "player.exe"));
        assert!(!matches_exe("Chrome", "chromehelper.exe"));
        assert!(!matches_exe("music", "cloudmusic.exe"));
        assert!(!matches_exe("", "music.exe"));
    }

    #[test]
    #[ignore = "requires Windows process loopback support"]
    fn process_loopback_probe() {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
            {
                let client = activate(std::process::id()).unwrap();
                let _reader: IAudioCaptureClient = client.GetService().unwrap();
                client.Start().unwrap();
                client.Stop().unwrap();
            }
            RoUninitialize();
        }
    }
}
