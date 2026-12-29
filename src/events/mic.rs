//! Звонок: какая программа слушает микрофон и слышно ли в него человека. О сеансах записи Windows сообщает сама.
use super::{app_name, ring, Cmd};
use crate::{sys, tasks, view};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{implement, Interface, Ref, Result, BOOL, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{PROPERTYKEY, S_OK};
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

/// Короче этого к микрофону обращаются и без звонка: проверка звука, голосовой набор.
const SHORT: f64 = 3.0;
/// Программа меняет микрофон или переподключается: это ещё тот же звонок.
const PAUSE: f64 = 2.0;

/// Они слушают микрофон всегда или по службе: драйверы, шумоподавление, запись последних минут игры, голосовые помощники.
const SERVANTS: [&str; 13] = ["audiodg", "svchost", "speechruntime", "nvcontainer", "nvsphelper64", "nvidia broadcast", "nvidia overlay", "nvidia share", "voicemeeter", "voicemeeterpro", "voicemeeter8", "steelseriessonar", "rtkauduservice64"];

pub fn servant(exe: &str) -> bool {
    let name = crate::start::stem(exe).to_lowercase();
    SERVANTS.contains(&name.as_str())
}

/// Когда звонок начался и кончился по-настоящему.
#[derive(Default)]
pub struct Call {
    since: Option<f64>,
    ended: Option<f64>,
    pub on: bool,
}

impl Call {
    /// `busy`: микрофон сейчас слушают. true: звонок начался или кончился.
    pub fn turn(&mut self, now: f64, busy: bool) -> bool {
        let was = self.on;
        if busy {
            self.ended = None;
            let since = *self.since.get_or_insert(now);
            self.on |= now - since >= SHORT;
        } else if self.on {
            let ended = *self.ended.get_or_insert(now);
            if now - ended >= PAUSE {
                *self = Call::default();
            }
        } else {
            self.since = None;
        }
        was != self.on
    }

    /// Когда посмотреть снова: само по себе известие об этом не придёт.
    pub fn due(&self) -> Option<f64> {
        match (self.since, self.ended) {
            (Some(s), _) if !self.on => Some(s + SHORT),
            (_, Some(e)) if self.on => Some(e + PAUSE),
            _ => None,
        }
    }
}

/// Кто слушает, словами: «Discord», «Discord и OBS Studio», «Discord и ещё 2».
pub fn names(all: &[String]) -> String {
    match all {
        [] => t!("Программа", "An app").into(),
        [a] => a.clone(),
        [a, b] => f!("{a} и {b}", "{a} and {b}"),
        [a, rest @ ..] => f!("{a} и ещё {}", "{a} and {} more", rest.len()),
    }
}

/// Любая перемена у микрофонов будит поток событий, а он уже смотрит сам. В самом известии Windows спрашивать ничего нельзя.
#[implement(IAudioSessionEvents, IAudioSessionNotification, IMMNotificationClient)]
struct Bell;

/// Выключили ли микрофон. Громкость его программы для звонков правят сами по многу раз в секунду, это нам неинтересно.
#[implement(IAudioEndpointVolumeCallback)]
struct Muted(AtomicBool);

fn stir() -> Result<()> {
    ring(Cmd::Mic);
    Ok(())
}

#[allow(non_snake_case)]
impl IAudioSessionEvents_Impl for Bell_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> { Ok(()) }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> { Ok(()) }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> Result<()> { Ok(()) }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> { Ok(()) }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> { Ok(()) }
    fn OnStateChanged(&self, _: AudioSessionState) -> Result<()> { stir() }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> { stir() }
}

#[allow(non_snake_case)]
impl IAudioSessionNotification_Impl for Bell_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> Result<()> { stir() }
}

#[allow(non_snake_case)]
impl IMMNotificationClient_Impl for Bell_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> { ring(Cmd::Mics); Ok(()) }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> { ring(Cmd::Mics); Ok(()) }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> { ring(Cmd::Mics); Ok(()) }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> { Ok(()) }
}

#[allow(non_snake_case)]
impl IAudioEndpointVolumeCallback_Impl for Muted_Impl {
    fn OnNotify(&self, d: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        let now = unsafe { d.as_ref() }.is_some_and(|d| d.bMuted.as_bool());
        if self.0.swap(now, Ordering::Relaxed) != now { stir() } else { Ok(()) }
    }
}

fn take(s: PWSTR) -> String {
    unsafe {
        let out = s.to_string().unwrap_or_default();
        CoTaskMemFree(Some(s.0 as _));
        out
    }
}

/// Один микрофон и сеансы записи на нём.
struct Ear {
    id: String,
    all: IAudioSessionManager2,
    level: IAudioEndpointVolume,
    volume: IAudioEndpointVolumeCallback,
    known: HashMap<String, IAudioSessionControl2>,
}

/// Микрофоны и то, что мы с ними сделали.
pub struct Mic {
    list: IMMDeviceEnumerator,
    ears: Vec<Ear>,
    /// Микрофоны, которые выключили мы: после звонка вернуть.
    ours: Vec<String>,
    /// Проверка за краем экрана: настоящий микрофон не трогаем, только делаем вид.
    pretend: Option<bool>,
    sessions: IAudioSessionEvents,
    born: IAudioSessionNotification,
    devices: IMMNotificationClient,
}

/// Кто слушает прямо сейчас.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct Heard {
    /// Имя и программа.
    pub who: Vec<(String, String)>,
    pub muted: bool,
}

/// Запись о выключенных нами микрофонах. Лежит, пока идёт звонок: островок закрыли или обновили посреди него,
/// и включать микрофон за человека нельзя, а вот после звонка вернуть надо.
fn mark() -> PathBuf {
    sys::data_dir().join("muted")
}

pub fn owed() -> bool {
    mark().exists()
}

impl Mic {
    pub fn open() -> Result<Mic> {
        unsafe {
            let list: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let bell = windows::core::ComObject::new(Bell);
            let ours = std::fs::read_to_string(mark()).unwrap_or_default().lines().map(String::from).collect();
            let mut me = Mic { list, ears: Vec::new(), ours, pretend: None, sessions: bell.to_interface(), born: bell.to_interface(), devices: bell.to_interface() };
            me.list.RegisterEndpointNotificationCallback(&me.devices)?;
            me.find();
            Ok(me)
        }
    }

    /// Микрофоны подключили или отключили.
    pub fn find(&mut self) {
        let one = |id: &str| self.ear(id).ok();
        let ids = self.present().unwrap_or_default();
        let new: Vec<Ear> = ids.iter().filter(|id| !self.ears.iter().any(|e| e.id == **id)).filter_map(|id| one(id)).collect();
        let (stay, gone) = std::mem::take(&mut self.ears).into_iter().partition(|e| ids.contains(&e.id));
        self.ears = stay;
        self.ears.extend(new);
        gone.into_iter().for_each(|e: Ear| self.leave(e));
    }

    fn present(&self) -> Result<Vec<String>> {
        unsafe {
            let all = self.list.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
            Ok((0..all.GetCount()?).filter_map(|n| all.Item(n).ok()?.GetId().ok().map(take)).collect())
        }
    }

    fn device(&self, id: &str) -> Result<IMMDevice> {
        unsafe { self.list.GetDevice(&HSTRING::from(id)) }
    }

    fn ear(&self, id: &str) -> Result<Ear> {
        unsafe {
            let d = self.device(id)?;
            let all: IAudioSessionManager2 = d.Activate(CLSCTX_ALL, None)?;
            let level: IAudioEndpointVolume = d.Activate(CLSCTX_ALL, None)?;
            all.RegisterSessionNotification(&self.born)?;
            let volume: IAudioEndpointVolumeCallback = Muted(AtomicBool::new(level.GetMute().is_ok_and(|m| m.as_bool()))).into();
            let _ = level.RegisterControlChangeNotify(&volume);
            Ok(Ear { id: id.into(), all, level, volume, known: HashMap::new() })
        }
    }

    fn leave(&self, e: Ear) {
        unsafe {
            for s in e.known.values() {
                let _ = s.UnregisterAudioSessionNotification(&self.sessions);
            }
            let _ = e.level.UnregisterControlChangeNotify(&e.volume);
            let _ = e.all.UnregisterSessionNotification(&self.born);
        }
    }

    /// Обойти сеансы записи. Заодно подписываемся на новые: без обхода Windows о них и не рассказывает.
    pub fn look(&mut self) -> Heard {
        let own = std::env::current_exe().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
        let mut out = Heard::default();
        for e in &mut self.ears {
            let mut busy = false;
            for (id, s) in sessions(&e.all).unwrap_or_default() {
                let on = unsafe { s.GetState() } == Ok(AudioSessionStateActive);
                e.known.entry(id).or_insert_with(|| {
                    let _ = unsafe { s.RegisterAudioSessionNotification(&self.sessions) };
                    s.clone()
                });
                if !on || unsafe { s.IsSystemSoundsSession() } == S_OK {
                    continue;
                }
                let Some(exe) = unsafe { s.GetProcessId() }.ok().filter(|p| *p != 0).and_then(tasks::path) else { continue };
                if exe.to_lowercase() == own || servant(&exe) {
                    continue;
                }
                busy = true;
                if !out.who.iter().any(|w| w.1 == exe) {
                    out.who.push((app_name(&exe), exe));
                }
            }
            // закончившиеся сеансы больше не нужны
            e.known.retain(|_, s| {
                let live = unsafe { s.GetState() }.is_ok_and(|s| s != AudioSessionStateExpired);
                if !live {
                    let _ = unsafe { s.UnregisterAudioSessionNotification(&self.sessions) };
                }
                live
            });
            out.muted |= busy && unsafe { e.level.GetMute() }.is_ok_and(|m| m.as_bool());
        }
        out.muted = self.pretend.unwrap_or(out.muted);
        // включили в другом месте: возвращать больше нечего
        if !self.ours.is_empty() {
            let still: Vec<String> = self.ours.iter().filter(|id| self.muted(id) != Some(false)).cloned().collect();
            if still != self.ours {
                self.ours = still;
                self.write();
            }
        }
        out
    }

    /// None: микрофон отключён, спросить не у кого.
    fn muted(&self, id: &str) -> Option<bool> {
        let level = self.ears.iter().find(|e| e.id == id)?;
        unsafe { level.level.GetMute() }.ok().map(|m| m.as_bool())
    }

    fn write(&self) {
        if self.ours.is_empty() {
            let _ = std::fs::remove_file(mark());
        } else {
            if sys::keep(&mark(), &self.ours.join("\n")).is_err() { crate::log::note("ошибка записи локальных данных"); }
        }
    }

    /// Выключаем тот микрофон, который сейчас слушают: у программы он бывает и не главный.
    pub fn mute(&mut self, on: bool) {
        if view::window::quiet() {
            self.pretend = Some(on);
            return;
        }
        for e in &self.ears {
            let listens = sessions(&e.all).unwrap_or_default().iter().any(|(_, s)| unsafe { s.GetState() } == Ok(AudioSessionStateActive));
            let was = unsafe { e.level.GetMute() }.is_ok_and(|m| m.as_bool());
            if was == on || on && !listens {
                continue;
            }
            // включить просят при выключенном не нами: значит, человеку нужен именно включённый
            if !on && !listens && !self.ours.contains(&e.id) {
                continue;
            }
            if unsafe { e.level.SetMute(on, std::ptr::null()) }.is_ok() {
                self.ours.retain(|id| *id != e.id);
                if on {
                    self.ours.push(e.id.clone());
                }
            }
        }
        self.write();
        crate::log::note(if on { "микрофон выключен из островка" } else { "микрофон включён из островка" });
    }

    /// Звонок кончился: что выключали, включаем обратно.
    pub fn restore(&mut self) {
        self.pretend = None;
        if self.ours.is_empty() {
            return;
        }
        for id in std::mem::take(&mut self.ours) {
            let level: Result<IAudioEndpointVolume> = self.device(&id).and_then(|d| unsafe { d.Activate(CLSCTX_ALL, None) });
            if level.and_then(|l| unsafe { l.SetMute(false, std::ptr::null()) }).is_err() {
                // микрофон вынули: вернём, когда вставят снова
                self.ours.push(id);
            }
        }
        self.write();
        crate::log::note("звонок кончился, микрофон снова включён");
    }

    /// Выключенные нами ещё ждут возврата.
    pub fn owes(&self) -> bool {
        !self.ours.is_empty()
    }
}

fn sessions(all: &IAudioSessionManager2) -> Result<Vec<(String, IAudioSessionControl2)>> {
    unsafe {
        let list = all.GetSessionEnumerator()?;
        Ok((0..list.GetCount()?).filter_map(|n| {
            let s: IAudioSessionControl2 = list.GetSession(n).ok()?.cast().ok()?;
            Some((take(s.GetSessionInstanceIdentifier().ok()?), s))
        }).collect())
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        std::mem::take(&mut self.ears).into_iter().for_each(|e| self.leave(e));
        let _ = unsafe { self.list.UnregisterEndpointNotificationCallback(&self.devices) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls() {
        let mut c = Call::default();
        assert!(!c.turn(0.0, true) && c.due() == Some(3.0));
        assert!(!c.turn(2.9, false) && c.due().is_none(), "короткое обращение не показываем");
        assert!(!c.turn(10.0, true) && !c.turn(12.0, true));
        assert!(c.turn(13.0, true) && c.on && c.due().is_none());
        // переподключился за секунду: тот же звонок
        assert!(!c.turn(20.0, false) && c.due() == Some(22.0));
        assert!(!c.turn(21.0, true) && c.due().is_none());
        assert!(!c.turn(30.0, false) && c.turn(32.0, false) && !c.on);
        assert!(!c.turn(33.0, true) && c.due() == Some(36.0), "следующий звонок считаем заново");
    }

    #[test]
    fn who() {
        let n = |l: &[&str]| names(&l.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!([n(&["Discord"]), n(&["Discord", "OBS Studio"]), n(&["Discord", "a", "b"]), n(&[])], ["Discord", "Discord и OBS Studio", "Discord и ещё 2", "Программа"]);
        assert!(servant(r"C:\Windows\System32\AUDIODG.exe") && servant(r"C:\x\nvcontainer.exe") && !servant(r"C:\x\Discord.exe"));
    }

    /// Обойти настоящие микрофоны, ничего не меняя: `cargo test -- --ignored ears`.
    #[test]
    #[ignore]
    fn ears() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut m = Mic::open().unwrap();
        let h = m.look();
        println!("микрофонов {}, сеансов {}, слушают {}", m.ears.len(), m.ears.iter().map(|e| e.known.len()).sum::<usize>(), h.who.len());
        assert!(!m.owes());
    }
}
