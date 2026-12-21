//! rf-nav-sound: plays "Windows Navigation Start.wav" whenever a rustyfiles
//! window changes its title (= you entered / left a folder, or switched tab).
//!
//! Event driven (SetWinEventHook): 0% CPU while idle, no polling, no crates.
//!
//! Usage:  rf-nav-sound.exe [--exe rustyfiles.exe] [--wav "C:\path\sound.wav"]
#![windows_subsystem = "windows"]

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::time::{Duration, Instant};

type Hwnd = *mut c_void;

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}
#[repr(C)]
struct Msg {
    hwnd: Hwnd,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    pt: Point,
}

type WinEventProc = unsafe extern "system" fn(Hwnd, u32, Hwnd, i32, i32, u32, u32);
type EnumProc = unsafe extern "system" fn(Hwnd, isize) -> i32;

#[link(name = "user32")]
extern "system" {
    fn SetWinEventHook(
        min: u32,
        max: u32,
        hmod: *mut c_void,
        proc_: WinEventProc,
        pid: u32,
        tid: u32,
        flags: u32,
    ) -> *mut c_void;
    fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const Msg) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
    fn GetWindowTextW(hwnd: Hwnd, buf: *mut u16, max: i32) -> i32;
    fn IsWindowVisible(hwnd: Hwnd) -> i32;
    fn GetWindow(hwnd: Hwnd, cmd: u32) -> Hwnd;
    fn EnumWindows(proc_: EnumProc, lparam: isize) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
    fn QueryFullProcessImageNameW(h: *mut c_void, flags: u32, buf: *mut u16, size: *mut u32) -> i32;
    fn CloseHandle(h: *mut c_void) -> i32;
    fn CreateMutexW(attrs: *mut c_void, owner: i32, name: *const u16) -> *mut c_void;
    fn GetLastError() -> u32;
}
#[link(name = "winmm")]
extern "system" {
    fn PlaySoundW(sound: *const u16, hmod: *mut c_void, flags: u32) -> i32;
}

const EVENT_OBJECT_NAMECHANGE: u32 = 0x800C;
const WINEVENT_OUTOFCONTEXT: u32 = 0;
const WINEVENT_SKIPOWNPROCESS: u32 = 2;
const OBJID_WINDOW: i32 = 0;
const GW_OWNER: u32 = 4;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const ERROR_ALREADY_EXISTS: u32 = 183;
const SND_ASYNC: u32 = 0x1;
const SND_NODEFAULT: u32 = 0x2;
const SND_FILENAME: u32 = 0x2_0000;
const DEBOUNCE: Duration = Duration::from_millis(80);

struct State {
    exe: String,         // lower-case process file name to watch
    wav: Vec<u16>,       // NUL terminated wide path
    titles: HashMap<usize, String>,
    last_play: Option<Instant>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

unsafe fn is_target(hwnd: Hwnd, exe: &str) -> bool {
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 {
        return false;
    }
    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if h.is_null() {
        return false;
    }
    let mut buf = [0u16; 520];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
    CloseHandle(h);
    if ok == 0 {
        return false;
    }
    let path = String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
    path.rsplit('\\').next() == Some(exe)
}

unsafe fn title_of(hwnd: Hwnd) -> String {
    let mut buf = [0u16; 1024];
    let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    if n <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..n as usize])
}

/// Top-level, visible, un-owned window (skips copy/progress/property dialogs).
unsafe fn is_main_window(hwnd: Hwnd) -> bool {
    IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, GW_OWNER).is_null()
}

unsafe extern "system" fn on_name_change(
    _hook: Hwnd,
    _event: u32,
    hwnd: Hwnd,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if hwnd.is_null() || id_object != OBJID_WINDOW || id_child != 0 || !is_main_window(hwnd) {
        return;
    }
    STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let st = match guard.as_mut() {
            Some(s) => s,
            None => return,
        };
        if !is_target(hwnd, &st.exe) {
            return;
        }
        let title = title_of(hwnd);
        if title.is_empty() {
            return;
        }
        if st.titles.len() > 64 {
            st.titles.clear();
        }
        let prev = st.titles.insert(hwnd as usize, title.clone());
        // First time we see this window: remember its title, stay silent.
        let changed = matches!(prev, Some(p) if p != title);
        if !changed {
            return;
        }
        let now = Instant::now();
        if let Some(t) = st.last_play {
            if now.duration_since(t) < DEBOUNCE {
                return;
            }
        }
        st.last_play = Some(now);
        PlaySoundW(
            st.wav.as_ptr(),
            std::ptr::null_mut(),
            SND_FILENAME | SND_ASYNC | SND_NODEFAULT,
        );
    });
}

/// Remember current titles at start-up so the very first navigation is audible.
unsafe extern "system" fn seed(hwnd: Hwnd, _l: isize) -> i32 {
    if is_main_window(hwnd) {
        STATE.with(|cell| {
            if let Some(st) = cell.borrow_mut().as_mut() {
                if is_target(hwnd, &st.exe) {
                    let t = title_of(hwnd);
                    if !t.is_empty() {
                        st.titles.insert(hwnd as usize, t);
                    }
                }
            }
        });
    }
    1
}

fn main() {
    let mut exe = String::from("rustyfiles.exe");
    let mut wav = std::env::var("SystemRoot")
        .map(|r| format!(r"{r}\Media\Windows Navigation Start.wav"))
        .unwrap_or_else(|_| r"C:\Windows\Media\Windows Navigation Start.wav".into());

    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--exe" => {
                if let Some(v) = args.next() {
                    exe = v;
                }
            }
            "--wav" => {
                if let Some(v) = args.next() {
                    wav = v;
                }
            }
            _ => {}
        }
    }

    unsafe {
        // Single instance.
        let _m = CreateMutexW(std::ptr::null_mut(), 0, wide("rf-nav-sound-single").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }

        STATE.with(|c| {
            *c.borrow_mut() = Some(State {
                exe: exe.to_lowercase(),
                wav: wide(&wav),
                titles: HashMap::new(),
                last_play: None,
            })
        });
        EnumWindows(seed, 0);

        let hook = SetWinEventHook(
            EVENT_OBJECT_NAMECHANGE,
            EVENT_OBJECT_NAMECHANGE,
            std::ptr::null_mut(),
            on_name_change,
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        if hook.is_null() {
            return;
        }

        let mut msg: Msg = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
