//! Windows. Only documented system calls, no helper programs.

use super::*;
use std::collections::HashMap;
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS, SetSuspendState};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BSTR, Interface, PCWSTR, PWSTR, w};

/// Ending one of these would take the system or the user's screen reader away.
const PROTECTED: [&str; 18] = [
    "system", "registry", "smss", "csrss", "wininit", "winlogon", "services", "lsass", "svchost", "dwm", "explorer", "fontdrvhost", "memory compression", "audiodg", "nvda", "jfw",
    "narrator", "zoomtext",
];
const SCREEN_READERS: [&str; 4] = ["nvda", "jfw", "narrator", "zoomtext"];

fn may_end(name: &str) -> Done {
    if PROTECTED.contains(&name) || ours(name) { Err(format!("I don't end {name}, because the computer or your screen reader needs it.")) } else { Ok(()) }
}

/// Calls `pressed` whenever these keys are pressed, whatever window is in front.
pub fn hotkey(keys: &str, pressed: impl Fn() + Send + 'static) {
    let mut held = MOD_NOREPEAT;
    let mut last = None;
    for k in keys.split('+').map(str::trim).filter(|k| !k.is_empty()) {
        match k {
            "ctrl" => held |= MOD_CONTROL,
            "alt" => held |= MOD_ALT,
            "shift" => held |= MOD_SHIFT,
            "win" => held |= MOD_WIN,
            k => last = key(k),
        }
    }
    let Some(last) = last else { return };
    std::thread::spawn(move || unsafe {
        if RegisterHotKey(None, 1, held, last.0 as u32).is_err() {
            return; // Another program uses it. The wake word still works.
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.message == WM_HOTKEY {
                pressed();
            }
        }
    });
}

/// Starts a helper program without a window that ends together with this one, even after a crash.
pub fn start_helper(c: &mut std::process::Command) -> std::io::Result<std::process::Child> {
    use std::os::windows::{io::AsRawHandle, process::CommandExt};
    use windows::Win32::System::JobObjects::*;
    static JOB: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
    let child = c.creation_flags(CREATE_NO_WINDOW.0).spawn()?;
    // The job stays open until this program ends. Then Windows ends everything in it.
    let job = *JOB.get_or_init(|| unsafe {
        let Ok(job) = CreateJobObjectW(None, None) else { return 0 };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let _ = SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size_of_val(&limits) as u32);
        job.0 as isize
    });
    if job != 0 {
        unsafe { _ = AssignProcessToJobObject(HANDLE(job as *mut _), HANDLE(child.as_raw_handle())) };
    }
    Ok(child)
}

pub struct Real;

impl Real {
    pub fn new() -> Self {
        // Harmless if the thread already did it.
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
        Real
    }
}

fn say(e: windows::core::Error) -> String {
    e.message()
}

fn plain(s: BSTR) -> String {
    String::from_utf16_lossy(&s)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn program_of(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
        _ = CloseHandle(p);
        ok.ok()?;
        let path = String::from_utf16_lossy(&buf[..n as usize]);
        Some(std::path::Path::new(&path).file_stem()?.to_string_lossy().to_lowercase())
    }
}

fn hwnd(w: &Window) -> HWND {
    HWND(w.id as *mut _)
}

unsafe extern "system" fn collect(h: HWND, to: LPARAM) -> windows::core::BOOL {
    unsafe {
        let list = &mut *(to.0 as *mut Vec<Window>);
        let mut cloaked = 0u32;
        _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
        let tool = GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
        if IsWindowVisible(h).as_bool() && cloaked == 0 && !tool {
            let mut buf = [0u16; 512];
            let n = GetWindowTextW(h, &mut buf);
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
            if n > 0 && title != "Program Manager" {
                list.push(Window { id: h.0 as isize, title, program: program_of(pid).unwrap_or_default() });
            }
        }
        true.into()
    }
}

fn endpoint() -> windows::core::Result<IMMDevice> {
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        all.GetDefaultAudioEndpoint(eRender, eMultimedia)
    }
}

fn key(name: &str) -> Option<VIRTUAL_KEY> {
    Some(match name {
        "ctrl" => VK_CONTROL,
        "alt" => VK_MENU,
        "shift" => VK_SHIFT,
        "win" => VK_LWIN,
        "enter" => VK_RETURN,
        "tab" => VK_TAB,
        "escape" => VK_ESCAPE,
        "space" => VK_SPACE,
        "backspace" => VK_BACK,
        "delete" => VK_DELETE,
        "up" => VK_UP,
        "down" => VK_DOWN,
        "left" => VK_LEFT,
        "right" => VK_RIGHT,
        "home" => VK_HOME,
        "end" => VK_END,
        "pageup" => VK_PRIOR,
        "pagedown" => VK_NEXT,
        _ => {
            if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()).filter(|n| (1..=12).contains(n)) {
                VIRTUAL_KEY(VK_F1.0 + n - 1)
            } else {
                let c = name.chars().next().filter(|c| name.len() == 1 && c.is_ascii_alphanumeric())?;
                VIRTUAL_KEY(c.to_ascii_uppercase() as u16)
            }
        }
    })
}

fn stroke(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
}

/// The key events for "ctrl+shift+s": all down in order, then up in reverse.
fn chord(keys: &str) -> Option<Vec<INPUT>> {
    let all: Vec<VIRTUAL_KEY> = keys.split('+').map(key).collect::<Option<_>>()?;
    let down = all.iter().map(|k| stroke(*k, 0, KEYBD_EVENT_FLAGS(0)));
    let up = all.iter().rev().map(|k| stroke(*k, 0, KEYEVENTF_KEYUP));
    Some(down.chain(up).collect())
}

fn letters(text: &str) -> Vec<INPUT> {
    let mut out = Vec::new();
    for unit in text.encode_utf16() {
        if unit == b'\n' as u16 {
            out.extend([stroke(VK_RETURN, 0, KEYBD_EVENT_FLAGS(0)), stroke(VK_RETURN, 0, KEYEVENTF_KEYUP)]);
        } else {
            out.extend([stroke(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE), stroke(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]);
        }
    }
    out
}

fn send(events: &[INPUT]) -> Done {
    let n = unsafe { SendInput(events, size_of::<INPUT>() as i32) };
    if n as usize == events.len() { Ok(()) } else { Err("Windows did not accept the keys. The window in front may belong to an administrator.".into()) }
}

fn cpu_times() -> HashMap<u32, (String, u64)> {
    let mut out = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            let file = String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase();
            let name = file.strip_suffix(".exe").unwrap_or(&file).to_string();
            let mut busy = 0;
            if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID) {
                let (mut a, mut b, mut kernel, mut user) = Default::default();
                if GetProcessTimes(p, &mut a, &mut b, &mut kernel, &mut user).is_ok() {
                    busy = ticks(kernel) + ticks(user);
                }
                _ = CloseHandle(p);
            }
            out.insert(e.th32ProcessID, (name, busy));
            more = Process32NextW(snap, &mut e).is_ok();
        }
        _ = CloseHandle(snap);
    }
    out
}

fn ticks(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}

fn memory(pid: u32) -> u64 {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return 0 };
        let mut m = PROCESS_MEMORY_COUNTERS::default();
        let ok = K32GetProcessMemoryInfo(p, &mut m, size_of::<PROCESS_MEMORY_COUNTERS>() as u32).as_bool();
        _ = CloseHandle(p);
        if ok { m.WorkingSetSize as u64 } else { 0 }
    }
}

fn automation() -> windows::core::Result<IUIAutomation> {
    unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
}

/// Text of a document or an input field, at most `limit` characters.
fn text_of(e: &IUIAutomationElement, limit: i32) -> Option<String> {
    unsafe {
        if let Ok(p) = e.GetCurrentPattern(UIA_TextPatternId).and_then(|p| p.cast::<IUIAutomationTextPattern>()) {
            let mut out = String::new();
            if let Ok(parts) = p.GetVisibleRanges() {
                for i in 0..parts.Length().unwrap_or(0) {
                    if let Ok(t) = parts.GetElement(i).and_then(|r| r.GetText(limit)) {
                        out.push_str(&plain(t));
                        out.push(' ');
                    }
                }
            }
            if !out.trim().is_empty() {
                return Some(out.trim().to_string());
            }
        }
        let v = e.GetCurrentPattern(UIA_ValuePatternId).and_then(|p| p.cast::<IUIAutomationValuePattern>()).ok()?;
        let t = plain(v.CurrentValue().ok()?);
        (!t.trim().is_empty()).then_some(t)
    }
}

impl Computer for Real {
    fn programs(&mut self) -> Vec<(String, String)> {
        let list = || -> windows::core::Result<Vec<(String, String)>> {
            unsafe {
                let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
                let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
                let mut out = Vec::new();
                loop {
                    let mut one = [None];
                    let mut n = 0;
                    if items.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                        break;
                    }
                    let Some(item) = one[0].take() else { break };
                    let text = |kind| item.GetDisplayName(kind).ok().and_then(|p: PWSTR| {
                        let s = p.to_string().ok();
                        CoTaskMemFree(Some(p.0 as *const _));
                        s
                    });
                    if let (Some(name), Some(id)) = (text(SIGDN_NORMALDISPLAY), text(SIGDN_PARENTRELATIVEPARSING)) {
                        out.push((name, format!("shell:AppsFolder\\{id}")));
                    }
                }
                Ok(out)
            }
        };
        list().unwrap_or_default()
    }

    fn open(&mut self, target: &str) -> Done {
        let t = wide(target);
        let r = unsafe { ShellExecuteW(None, w!("open"), PCWSTR(t.as_ptr()), None, None, SW_SHOWNORMAL) };
        if r.0 as usize > 32 { Ok(()) } else { Err("Windows could not start it.".into()) }
    }

    fn windows(&mut self) -> Vec<Window> {
        let mut list: Vec<Window> = Vec::new();
        unsafe { _ = EnumWindows(Some(collect), LPARAM(&mut list as *mut _ as isize)) };
        list
    }

    fn close(&mut self, w: &Window) -> Done {
        unsafe { PostMessageW(Some(hwnd(w)), WM_CLOSE, WPARAM(0), LPARAM(0)) }.map_err(say)
    }

    fn bring_to_front(&mut self, w: &Window) -> Done {
        unsafe {
            if IsIconic(hwnd(w)).as_bool() {
                _ = ShowWindow(hwnd(w), SW_RESTORE);
            }
            // Windows only lets the program that got the last input change the front window.
            send(&[stroke(VK_MENU, 0, KEYBD_EVENT_FLAGS(0)), stroke(VK_MENU, 0, KEYEVENTF_KEYUP)])?;
            if SetForegroundWindow(hwnd(w)).as_bool() { Ok(()) } else { Err("Windows kept the other window in front.".into()) }
        }
    }

    fn minimise(&mut self, w: &Window) -> Done {
        unsafe { _ = ShowWindow(hwnd(w), SW_MINIMIZE) };
        Ok(())
    }

    fn maximise(&mut self, w: &Window) -> Done {
        unsafe { _ = ShowWindow(hwnd(w), SW_MAXIMIZE) };
        Ok(())
    }

    fn processes(&mut self) -> Vec<Process> {
        let now = || unsafe { ticks(GetSystemTimeAsFileTime()) };
        let (a, t) = (cpu_times(), now());
        std::thread::sleep(Duration::from_millis(400));
        let (b, passed) = (cpu_times(), (now() - t).max(1));
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
        let mut sum: HashMap<String, (u64, f32)> = HashMap::new();
        for (pid, (name, busy)) in b {
            let before = a.get(&pid).map_or(busy, |x| x.1);
            let e = sum.entry(name).or_default();
            e.0 += memory(pid);
            e.1 += busy.saturating_sub(before) as f32 / passed as f32 * 100.0 / cores;
        }
        // Process 0 counts the idle time.
        sum.into_iter().filter(|(n, _)| n != "[system process]").map(|(name, (m, cpu_percent))| Process { name, memory_mb: m >> 20, cpu_percent }).collect()
    }

    fn end(&mut self, name: &str) -> Done<usize> {
        may_end(name)?;
        let mut n = 0;
        for (pid, (found, _)) in cpu_times() {
            if found == name {
                unsafe {
                    if let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                        n += TerminateProcess(p, 1).is_ok() as usize;
                        _ = CloseHandle(p);
                    }
                }
            }
        }
        if n > 0 { Ok(n) } else { Err(format!("Windows does not let me end {name}.")) }
    }

    fn volume(&mut self) -> Done<u32> {
        let get = || -> windows::core::Result<f32> { unsafe { endpoint()?.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)?.GetMasterVolumeLevelScalar() } };
        get().map(|v| (v * 100.0).round() as u32).map_err(say)
    }

    fn set_volume(&mut self, percent: u32) -> Done {
        let set = || -> windows::core::Result<()> {
            unsafe {
                let v = endpoint()?.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)?;
                v.SetMasterVolumeLevelScalar(percent.min(100) as f32 / 100.0, std::ptr::null())?;
                v.SetMute(false, std::ptr::null())
            }
        };
        set().map_err(say)
    }

    fn mute_others(&mut self, mute: bool) -> Done {
        let set = || -> windows::core::Result<()> {
            unsafe {
                let all = endpoint()?.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)?.GetSessionEnumerator()?;
                for i in 0..all.GetCount()? {
                    let s: IAudioSessionControl2 = all.GetSession(i)?.cast()?;
                    let who = s.GetProcessId().ok().and_then(program_of).unwrap_or_default();
                    if !SCREEN_READERS.contains(&who.as_str()) && !ours(&who) {
                        s.cast::<ISimpleAudioVolume>()?.SetMute(mute, std::ptr::null())?;
                    }
                }
                Ok(())
            }
        };
        set().map_err(say)
    }

    fn type_text(&mut self, text: &str) -> Done {
        send(&letters(text))
    }

    fn press(&mut self, keys: &str) -> Done {
        send(&chord(keys).ok_or("I don't know that key.")?)
    }

    fn media(&mut self, what: Media) -> Done {
        let k = match what {
            Media::PlayPause => VK_MEDIA_PLAY_PAUSE,
            Media::Next => VK_MEDIA_NEXT_TRACK,
            Media::Previous => VK_MEDIA_PREV_TRACK,
        };
        send(&[stroke(k, 0, KEYBD_EVENT_FLAGS(0)), stroke(k, 0, KEYEVENTF_KEYUP)])
    }

    fn window_text(&mut self) -> Done<String> {
        const ENOUGH: usize = 1500;
        let read = || -> windows::core::Result<String> {
            unsafe {
                let ui = automation()?;
                let root = ui.ElementFromHandle(GetForegroundWindow())?;
                let mut out = root.CurrentName().map(plain).unwrap_or_default();
                // All names in one call: asking element by element takes seconds in a browser.
                let ask = ui.CreateCacheRequest()?;
                ask.AddProperty(UIA_NamePropertyId)?;
                ask.AddProperty(UIA_ControlTypePropertyId)?;
                let shown = ui.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &false.into())?;
                let all = root.FindAllBuildCache(TreeScope_Descendants, &shown, &ask)?;
                let mut said = std::collections::HashSet::new();
                for i in 0..all.Length()? {
                    let e = all.GetElement(i)?;
                    let kind = e.CachedControlType()?;
                    let t = if kind == UIA_DocumentControlTypeId || kind == UIA_EditControlTypeId {
                        text_of(&e, ENOUGH as i32)
                    } else if kind == UIA_TextControlTypeId || kind == UIA_HyperlinkControlTypeId || kind == UIA_ButtonControlTypeId {
                        e.CachedName().ok().map(plain)
                    } else {
                        None
                    };
                    if let Some(t) = t.map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| t.len() > 1 && said.insert(t.clone())) {
                        out.push_str(". ");
                        out.push_str(&t);
                    }
                    if out.len() > ENOUGH {
                        break;
                    }
                }
                Ok(out)
            }
        };
        read().map_err(say)
    }

    fn focus_text(&mut self) -> Done<String> {
        let read = || -> windows::core::Result<String> {
            unsafe {
                let e = automation()?.GetFocusedElement()?;
                let mut parts = vec![plain(e.CurrentName()?), plain(e.CurrentLocalizedControlType()?)];
                if !e.CurrentIsPassword()?.as_bool() {
                    parts.extend(text_of(&e, 200));
                }
                Ok(parts.into_iter().filter(|p| !p.trim().is_empty()).collect::<Vec<_>>().join(", "))
            }
        };
        read().map_err(say)
    }

    fn clipboard(&mut self) -> Done<String> {
        unsafe {
            OpenClipboard(None).map_err(say)?;
            let text = GetClipboardData(13 /* CF_UNICODETEXT */).ok().and_then(|h| {
                let p = GlobalLock(HGLOBAL(h.0)) as *const u16;
                let s = (!p.is_null()).then(|| PCWSTR(p).to_string().ok()).flatten();
                _ = GlobalUnlock(HGLOBAL(h.0));
                s
            });
            _ = CloseClipboard();
            text.filter(|t| !t.trim().is_empty()).ok_or("There is no text in the clipboard.".into())
        }
    }

    fn battery(&mut self) -> Option<(u32, bool)> {
        let mut s = SYSTEM_POWER_STATUS::default();
        unsafe { GetSystemPowerStatus(&mut s) }.ok()?;
        (s.BatteryFlag & 128 == 0 && s.BatteryLifePercent <= 100).then_some((s.BatteryLifePercent as u32, s.ACLineStatus == 1))
    }

    fn power(&mut self, what: Power) -> Done {
        // Without a force switch, so that programs with unsaved work can still object.
        let run = |args: &[&str]| std::process::Command::new("shutdown.exe").args(args).status().map_err(|e| e.to_string()).and_then(|s| if s.success() { Ok(()) } else { Err("Windows refused.".into()) });
        match what {
            Power::Lock => unsafe { LockWorkStation() }.map_err(say),
            Power::Sleep => if unsafe { SetSuspendState(0, 0, 0) } != 0 { Ok(()) } else { Err("Windows refused to sleep.".into()) },
            Power::ShutDown => run(&["/s", "/t", "0"]),
            Power::Restart => run(&["/r", "/t", "0"]),
            Power::SignOut => run(&["/l"]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only builds the key events. Nothing is sent, because tests must not type into somebody's window.
    #[test]
    fn key_events() {
        let c = chord("ctrl+shift+s").unwrap();
        assert_eq!(c.len(), 6);
        assert!(chord("ctrl+likebutton").is_none());
        assert_eq!(letters("Hé\n").len(), 6);
    }

    /// Only asks the check. A test never gets near the call that ends programs.
    #[test]
    fn protected_programs_are_never_ended() {
        assert!(PROTECTED.iter().chain(&["sensation", "sensation-assistant"]).all(|p| may_end(p).is_err()));
        assert!(may_end("notepad").is_ok());
    }
}
