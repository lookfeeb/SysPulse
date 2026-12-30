use crate::error::{AppError, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Storage::Streams::DataReader,
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

#[derive(Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct IslandMedia {
    sources: Vec<String>,
    selected: String,
    title: String,
    artist: String,
    cover: Option<String>,
    playing: bool,
    can_toggle: bool,
    can_next: bool,
    can_previous: bool,
    elapsed: f64,
    duration: f64,
}

fn artwork(props: &Properties) -> windows::core::Result<String> {
    let stream = props.Thumbnail()?.OpenReadAsync()?.get()?;
    let size = stream.Size()?;
    if !(1..=1_048_576).contains(&size) {
        return Ok(String::new());
    }
    let input = stream.GetInputStreamAt(0)?;
    let reader = DataReader::CreateDataReader(&input)?;
    let mut data = vec![0; reader.LoadAsync(size as u32)?.get()? as usize];
    reader.ReadBytes(&mut data)?;
    let mime = if data.starts_with(b"\x89PNG") {
        "png"
    } else if data.starts_with(&[0xff, 0xd8, 0xff]) {
        "jpeg"
    } else {
        return Ok(String::new());
    };
    Ok(format!(
        "data:image/{mime};base64,{}",
        STANDARD.encode(data)
    ))
}

fn progress(position: f64, duration: f64, since: f64, rate: f64) -> f64 {
    (position + since.max(0.) * rate).clamp(0., duration.max(0.))
}

pub(super) fn read(source: String, action: String, previous: Vec<String>) -> Result<IslandMedia> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { RoUninitialize() }
        }
    }
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let _apartment = Apartment;
    let manager = Manager::RequestAsync()?.get()?;
    let sessions = manager.GetSessions()?;
    let mut list: Vec<Session> = Vec::new();
    let mut result = IslandMedia::default();
    for i in 0..sessions.Size()? {
        let session = sessions.GetAt(i)?;
        let app = session.SourceAppUserModelId()?.to_string();
        let mut id = app.clone();
        let mut n = 1;
        while result.sources.contains(&id) {
            n += 1;
            id = format!("{app} ({n})");
        }
        result.sources.push(id);
        list.push(session);
    }
    let found = result.sources.iter().position(|s| s == &source);
    if action != "read" && found.is_none() {
        return Err(AppError::NotFound("媒体会话已结束".into()));
    }
    if list.is_empty() {
        return Ok(result);
    }
    let index = found
        .or_else(|| {
            let current = manager.GetCurrentSession().ok()?;
            list.iter().position(|s| *s == current)
        })
        .unwrap_or(0);
    result.selected = result.sources[index].clone();
    let session = &list[index];
    let info = session.GetPlaybackInfo()?;
    let controls = info.Controls()?;
    result.playing = info.PlaybackStatus()? == Status::Playing;
    result.can_previous = controls.IsPreviousEnabled()?;
    result.can_next = controls.IsNextEnabled()?;
    let toggle = controls.IsPlayPauseToggleEnabled()?;
    result.can_toggle = toggle
        || if result.playing {
            controls.IsPauseEnabled()?
        } else {
            controls.IsPlayEnabled()?
        };
    if action != "read" {
        let accepted = match action.as_str() {
            "next" if result.can_next => session.TrySkipNextAsync()?.get()?,
            "previous" if result.can_previous => session.TrySkipPreviousAsync()?.get()?,
            "toggle" if toggle => session.TryTogglePlayPauseAsync()?.get()?,
            "toggle" if result.can_toggle && result.playing => session.TryPauseAsync()?.get()?,
            "toggle" if result.can_toggle => session.TryPlayAsync()?.get()?,
            _ => false,
        };
        if !accepted {
            return Err(AppError::Invalid("播放器未接受操作".into()));
        }
        return Ok(result);
    }
    if let Ok(props) = session.TryGetMediaPropertiesAsync().and_then(|op| op.get()) {
        result.title = props.Title().unwrap_or_default().to_string();
        result.artist = props.Artist().unwrap_or_default().to_string();
        if previous
            != [
                result.selected.as_str(),
                result.title.as_str(),
                result.artist.as_str(),
            ]
        {
            result.cover = Some(artwork(&props).unwrap_or_default());
        }
    }
    if let Ok(t) = session.GetTimelineProperties() {
        let start = t.StartTime()?.Duration as f64;
        result.duration = ((t.EndTime()?.Duration as f64 - start) / 1e7).max(0.);
        let position = (t.Position()?.Duration as f64 - start) / 1e7;
        let updated = t.LastUpdatedTime()?.UniversalTime;
        let since = if result.playing && updated > 0 {
            chrono::Utc::now().timestamp_millis() as f64 / 1000. + 11644473600.
                - updated as f64 / 1e7
        } else {
            0.
        };
        let rate = info.PlaybackRate().and_then(|r| r.Value()).unwrap_or(1.);
        result.elapsed = progress(position, result.duration, since, rate);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timeline_bounds_and_rates() {
        assert_eq!(progress(2., 10., 3., 1.5), 6.5);
        assert_eq!(progress(9., 10., 3., 1.), 10.);
        assert_eq!(progress(9., 0., 3., 1.), 0.);
        assert_eq!(progress(2., 10., -5., 1.), 2.);
    }

    #[test]
    #[ignore = "requires interactive Windows session"]
    fn island_media_read_probe() {
        let data = read(String::new(), "read".into(), vec![]).unwrap();
        println!("Media session count: {}", data.sources.len());
    }
}
