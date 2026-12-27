//! Музыка: то, что играет в любом плеере или браузере, через системное управление мультимедиа Windows.
use crate::{isle::Cover, sys, Msg};
use serde_json::{json, Value};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;
use tao::event_loop::EventLoopProxy;
use windows::core::Result;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Media::MediaPlaybackType;
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

pub enum Cmd {
    Toggle,
    Next,
    Prev,
    /// Место в треке, секунды.
    Seek(f64),
}

const TICK: Duration = Duration::from_millis(400);
/// Обложка часто приходит позже названия, поэтому после смены трека перечитываем её несколько раз.
const ART_TRIES: u32 = 8;

/// Время Windows (сотни наносекунд с 1601 года) в миллисекунды Unix, как `Date.now()` в интерфейсе.
fn unix_ms(t: i64) -> i64 {
    (t / 10_000 - 11_644_473_600_000).max(0)
}

fn snapshot(s: &Session) -> Result<Value> {
    let props = s.TryGetMediaPropertiesAsync()?.join()?;
    let title = props.Title()?.to_string();
    if title.is_empty() {
        return Err(E_FAIL.into()); // между треками плеер на миг отдаёт пустоту
    }
    let info = s.GetPlaybackInfo()?;
    let can = info.Controls()?;
    let time = s.GetTimelineProperties()?;
    let start = time.StartTime()?.Duration;
    let secs = |t: i64| (t - start).max(0) as f64 / 1e7;
    Ok(json!({
        "t": "media",
        "title": title,
        "artist": props.Artist()?.to_string(),
        "sung": sung(&s.SourceAppUserModelId().unwrap_or_default().to_string(), &props.AlbumTitle().unwrap_or_default().to_string(), props.PlaybackType().and_then(|t| t.Value()).is_ok_and(|t| t == MediaPlaybackType::Video)),
        "playing": info.PlaybackStatus()? == Status::Playing,
        "pos": secs(time.Position()?.Duration),
        "dur": secs(time.EndTime()?.Duration),
        "at": unix_ms(time.LastUpdatedTime()?.UniversalTime),
        "seek": can.IsPlaybackPositionEnabled()?,
        "next": can.IsNextEnabled()?,
        "prev": can.IsPreviousEnabled()?,
    }))
}

/// Играет песня, а не ролик или фильм: плеер, а в браузере сайт, который назвал альбом. Только такие сами ищут себе слова.
fn sung(app: &str, album: &str, video: bool) -> bool {
    const WEB: &str = "chrome|msedge|firefox|308046b0af4a39cb|opera|brave|vivaldi|browser|chromium|iexplore";
    let app = app.to_lowercase();
    !video && (!album.is_empty() || !WEB.split('|').any(|w| app.contains(w)))
}

/// Кого показывать, когда плееров несколько. Обычно решает Windows, но её выбор бывает на паузе
/// (видео в браузере), пока рядом играет музыка: тогда берём того, кто играет.
fn pick(m: &Manager) -> Option<Session> {
    let state = |s: &Session| s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).ok();
    let main = m.GetCurrentSession().ok()?;
    // при смене трека состояние на миг другое: это ещё не пауза
    if !matches!(state(&main), Some(Status::Paused | Status::Stopped)) {
        return Some(main);
    }
    m.GetSessions().ok().into_iter().flatten().find(|s| state(s) == Some(Status::Playing)).or(Some(main))
}

/// Файл картинки, как его отдал плеер.
fn art(s: &Session) -> Result<Vec<u8>> {
    sys::load(&s.TryGetMediaPropertiesAsync()?.join()?.Thumbnail()?.OpenReadAsync()?.join()?)
}

fn run(s: &Session, cmd: Cmd) -> Result<bool> {
    match cmd {
        Cmd::Toggle => s.TryTogglePlayPauseAsync()?.join(),
        Cmd::Next => s.TrySkipNextAsync()?.join(),
        Cmd::Prev => s.TrySkipPreviousAsync()?.join(),
        Cmd::Seek(to) => {
            let start = s.GetTimelineProperties()?.StartTime()?.Duration;
            s.TryChangePlaybackPositionAsync(start + (to.max(0.0) * 1e7) as i64)?.join()
        }
    }
}

pub fn watch(p: EventLoopProxy<Msg>, commands: Receiver<Cmd>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let send = |v: Value| p.send_event(Msg::ToUi(v)).is_ok();
    let (mut manager, mut told) = (None, false);
    let mut sent = Value::Null;
    let mut shown_art: Option<Vec<u8>> = None;
    let mut tries = 0;
    let mut missing = 0;
    loop {
        if manager.is_none() {
            manager = Manager::RequestAsync().and_then(|r| r.join()).inspect_err(|e| if !std::mem::replace(&mut told, true) {
                crate::log::note(format!("музыка: Windows не отвечает, код {:08X}", e.code().0));
            }).ok();
        }
        let session = manager.as_ref().and_then(pick);
        match session.as_ref().and_then(|s| snapshot(s).ok()) {
            Some(now) => {
                missing = 0;
                if now["title"] != sent["title"] || now["artist"] != sent["artist"] {
                    tries = ART_TRIES;
                }
                if now != sent {
                    if !send(now.clone()) {
                        return;
                    }
                    sent = now;
                }
            }
            None => {
                missing += 1;
                let gone = json!({"t": "media", "title": null});
                // один пустой ответ бывает и при смене трека: островок из-за него не дёргаем
                if missing >= 3 && sent != gone {
                    if !send(gone.clone()) {
                        return;
                    }
                    sent = gone;
                    shown_art = None;
                    tries = 0;
                }
            }
        }
        if let (Some(s), true) = (&session, tries > 0 && missing == 0) {
            tries -= 1;
            let found = art(s).ok();
            if found != shown_art && (found.is_some() || tries == 0) {
                let _ = p.send_event(Msg::Art(found.as_deref().and_then(Cover::of)));
                shown_art = found;
            }
        }
        // под игрой островка не видно; переключить песню можно и там, на просьбу отвечаем сразу
        let game = crate::HIDDEN.load(std::sync::atomic::Ordering::Relaxed);
        match commands.recv_timeout(if game { TICK * 5 } else { TICK }) {
            Ok(cmd) => {
                if let Some(s) = &session {
                    let _ = run(s, cmd);
                }
                std::thread::sleep(Duration::from_millis(60)); // плееру нужно мгновение, чтобы сообщить новое состояние
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn songs() {
        let sung = |app: &str, album: &str| super::sung(app, album, false);
        assert!(sung("Spotify.exe", "") && sung("ru.yandex.desktop.music", "") && sung("Chrome", "Альбом") && sung("", ""));
        assert!(!sung("Chrome", "") && !sung("MSEdge", "") && !sung("308046B0AF4A39CB", "") && !sung("YandexBrowser.exe", ""));
        assert!(!super::sung("VLC", "Альбом", true));
    }
}
