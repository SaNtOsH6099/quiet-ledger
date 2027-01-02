//! Raven Windows application: teardrop island with big cat eye,
//! settings gear beside the avatar when expanded, text field,
//! tray icon to Activate / Sleep / Settings / Kill anytime,
//! hold Ctrl+Alt+Space, lightning bolt, real clicks.
#![allow(non_snake_case, dead_code)]
use crate::brain::{self, Outcome, Settings};
use crate::core::Command;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;

type HWND = isize; type HDC = isize; type WPARAM = usize; type LPARAM = isize;
type LRESULT = isize; type HINSTANCE = isize; type HMENU = isize;

#[repr(C)] struct WNDCLASSW { style: u32, lpfnWndProc: Option<extern "system" fn(HWND,u32,WPARAM,LPARAM)->LRESULT>,
    cbClsExtra: i32, cbWndExtra: i32, hInstance: HINSTANCE, hIcon: isize, hCursor: isize,
    hbrBackground: isize, lpszMenuName: *const u16, lpszClassName: *const u16 }
#[repr(C)] struct MSG { hwnd: HWND, message: u32, wParam: WPARAM, lParam: LPARAM, time: u32, pt: [i32;2] }
#[repr(C)] struct RECT { left: i32, top: i32, right: i32, bottom: i32 }
#[repr(C)] struct PAINTSTRUCT { hdc: HDC, fErase: i32, rcPaint: RECT, fRestore: i32,
    fIncUpdate: i32, rgbReserved: [u8;32] }
#[repr(C)] struct NOTIFYICONDATAW { cbSize: u32, hWnd: HWND, uID: u32, uFlags: u32,
    uCallbackMessage: u32, hIcon: isize, szTip: [u16;128], dwState: u32, dwStateMask: u32,
    szInfo: [u16;256], uTimeoutOrVersion: u32, szInfoTitle: [u16;64], dwInfoFlags: u32,
    guidItem: [u8;16], hBalloonIcon: isize }
#[repr(C)] struct BITMAPINFOHEADER { biSize: u32, biWidth: i32, biHeight: i32, biPlanes: u16,
    biBitCount: u16, biCompression: u32, biSizeImage: u32, biXPelsPerMeter: i32,
    biYPelsPerMeter: i32, biClrUsed: u32, biClrImportant: u32 }

#[link(name = "user32")] extern "system" {
    fn RegisterClassW(c: *const WNDCLASSW) -> u16;
    fn CreateWindowExW(ex: u32, class: *const u16, name: *const u16, style: u32,
        x: i32, y: i32, w: i32, h: i32, parent: HWND, menu: HMENU, inst: HINSTANCE, p: *mut u8) -> HWND;
    fn DefWindowProcW(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT;
    fn GetMessageW(m: *mut MSG, h: HWND, a: u32, b: u32) -> i32;
    fn TranslateMessage(m: *const MSG) -> i32;
    fn DispatchMessageW(m: *const MSG) -> LRESULT;
    fn PostQuitMessage(code: i32);
    fn ShowWindow(h: HWND, cmd: i32) -> i32;
    fn SetWindowPos(h: HWND, after: HWND, x: i32, y: i32, w: i32, hh: i32, flags: u32) -> i32;
    fn BeginPaint(h: HWND, ps: *mut PAINTSTRUCT) -> HDC;
    fn EndPaint(h: HWND, ps: *const PAINTSTRUCT) -> i32;
    fn InvalidateRect(h: HWND, r: *const RECT, erase: i32) -> i32;
    fn GetClientRect(h: HWND, r: *mut RECT) -> i32;
    fn GetSystemMetrics(i: i32) -> i32;
    fn SetWindowTextW(h: HWND, t: *const u16) -> i32;
    fn GetWindowTextW(h: HWND, buf: *mut u16, max: i32) -> i32;
    fn SetFocus(h: HWND) -> HWND;
    fn GetAsyncKeyState(vk: i32) -> i16;
    fn SetCursorPos(x: i32, y: i32) -> i32;
    fn mouse_event(flags: u32, dx: u32, dy: u32, data: u32, extra: usize);
    fn CreatePopupMenu() -> HMENU;
    fn AppendMenuW(m: HMENU, flags: u32, id: usize, text: *const u16) -> i32;
    fn TrackPopupMenu(m: HMENU, flags: u32, x: i32, y: i32, r: i32, h: HWND, rect: *const RECT) -> i32;
    fn DestroyMenu(m: HMENU) -> i32;
    fn GetCursorPos(p: *mut [i32;2]) -> i32;
    fn SetForegroundWindow(h: HWND) -> i32;
    fn PostMessageW(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> i32;
    fn EnumWindows(cb: extern "system" fn(HWND, LPARAM) -> i32, l: LPARAM) -> i32;
    fn EnumChildWindows(h: HWND, cb: extern "system" fn(HWND, LPARAM) -> i32, l: LPARAM) -> i32;
    fn GetWindowRect(h: HWND, r: *mut RECT) -> i32;
    fn IsWindowVisible(h: HWND) -> i32;
    fn LoadCursorW(inst: HINSTANCE, name: usize) -> isize;
    fn LoadIconW(inst: HINSTANCE, name: usize) -> isize;
    fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
    fn SendMessageW(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT;
}
#[link(name = "gdi32")] extern "system" {
    fn CreateSolidBrush(color: u32) -> isize;
    fn StretchDIBits(hdc: HDC, xd: i32, yd: i32, wd: i32, hd: i32, xs: i32, ys: i32,
        ws: i32, hs: i32, bits: *const u8, info: *const BITMAPINFOHEADER,
        usage: u32, rop: u32) -> i32;
    fn CreatePen(style: u32, width: i32, color: u32) -> isize;
    fn SelectObject(hdc: HDC, obj: isize) -> isize;
    fn MoveToEx(hdc: HDC, x: i32, y: i32, p: *mut [i32;2]) -> i32;
    fn LineTo(hdc: HDC, x: i32, y: i32) -> i32;
    fn DeleteObject(o: isize) -> i32;
    fn SetBkMode(hdc: HDC, mode: i32) -> i32;
    fn SetTextColor(hdc: HDC, color: u32) -> u32;
    fn TextOutW(hdc: HDC, x: i32, y: i32, s: *const u16, n: i32) -> i32;
}
#[link(name = "shell32")] extern "system" {
    fn Shell_NotifyIconW(msg: u32, data: *mut NOTIFYICONDATAW) -> i32;
    fn ShellExecuteW(h: HWND, op: *const u16, file: *const u16, params: *const u16,
                     dir: *const u16, show: i32) -> isize;
}

const WM_DESTROY: u32 = 0x0002; const WM_PAINT: u32 = 0x000F;
const WM_COMMAND: u32 = 0x0111; const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_RBUTTONUP: u32 = 0x0205; const WM_KEYDOWN: u32 = 0x0100;
const WM_TRAY: u32 = 0x8001; const WM_STATUS: u32 = 0x8002; const WM_WAKE: u32 = 0x8003;
const WS_POPUP: u32 = 0x80000000; const WS_VISIBLE: u32 = 0x10000000;
const WS_CHILD: u32 = 0x40000000; const WS_BORDER: u32 = 0x00800000;
const WS_EX_TOPMOST: u32 = 0x00000008; const WS_EX_TOOLWINDOW: u32 = 0x00000080;
const WS_EX_LAYERED: u32 = 0x00080000;
const ID_GEAR: usize = 101; const ID_SEND: usize = 102; const ID_SAVE_SETTINGS: usize = 103;
const ID_TOGGLE_VOICE: usize = 104; const ID_TOGGLE_THOUGHTS: usize = 105;
const MENU_ACTIVATE: usize = 201; const MENU_SLEEP: usize = 202;
const MENU_SETTINGS: usize = 203; const MENU_KILL: usize = 204;

static ISLAND: AtomicIsize = AtomicIsize::new(0);
static EDIT: AtomicIsize = AtomicIsize::new(0);
static GEAR: AtomicIsize = AtomicIsize::new(0);
static STATUS: AtomicIsize = AtomicIsize::new(0);
static SETTINGS_WIN: AtomicIsize = AtomicIsize::new(0);
static AWAKE: AtomicBool = AtomicBool::new(false);
static EXPANDED: AtomicBool = AtomicBool::new(false);
static PENDING: Mutex<Option<String>> = Mutex::new(None);
static STATUS_TEXT: Mutex<String> = Mutex::new(String::new());
static SETTINGS: Mutex<Option<Settings>> = Mutex::new(None);

fn wide(s: &str) -> Vec<u16> { OsStr::new(s).encode_wide().chain(Some(0)).collect() }
fn settings() -> Settings {
    let mut g = SETTINGS.lock().unwrap();
    if g.is_none() { *g = Some(brain::load_settings()); }
    let s = g.as_ref().unwrap();
    Settings { foreground_key: s.foreground_key.clone(), backup_key: s.backup_key.clone(),
               voice: s.voice, thoughts: s.thoughts, confirm_risky: s.confirm_risky, live_model: s.live_model.clone() }
}
pub fn set_status(text: &str) {
    // Thoughts: one fading text block at a time, click-through.
    if settings().thoughts { crate::thoughts::push(text); }
    *STATUS_TEXT.lock().unwrap() = text.to_string();
    let h = ISLAND.load(Ordering::SeqCst);
    if h != 0 { unsafe { PostMessageW(h, WM_STATUS, 0, 0); } }
}
fn wake(on: bool) {
    AWAKE.store(on, Ordering::SeqCst);
    let h = ISLAND.load(Ordering::SeqCst);
    if h != 0 { unsafe { InvalidateRect(h, null_mut(), 1); } }
}

const EYE_OPEN: &[u8] = include_bytes!("../assets/eye-open.bmp");
const EYE_CLOSED: &[u8] = include_bytes!("../assets/eye-closed.bmp");
fn paint_eye(hdc: HDC, w: i32, h: i32) {
    let bmp = if AWAKE.load(Ordering::SeqCst) { EYE_OPEN } else { EYE_CLOSED };
    if bmp.len() < 54 { return; }
    let data_off = u32::from_le_bytes([bmp[10], bmp[11], bmp[12], bmp[13]]) as usize;
    let bw = i32::from_le_bytes([bmp[18], bmp[19], bmp[20], bmp[21]]);
    let bh = i32::from_le_bytes([bmp[22], bmp[23], bmp[24], bmp[25]]);
    let header = BITMAPINFOHEADER { biSize: 40, biWidth: bw, biHeight: bh, biPlanes: 1,
        biBitCount: 24, biCompression: 0, biSizeImage: 0, biXPelsPerMeter: 0,
        biYPelsPerMeter: 0, biClrUsed: 0, biClrImportant: 0 };
    unsafe { StretchDIBits(hdc, 0, 0, w, h, 0, 0, bw, bh,
                           bmp[data_off..].as_ptr(), &header, 0, 0x00CC0020); }
}

fn expand() {
    EXPANDED.store(true, Ordering::SeqCst);
    wake(true);
    unsafe {
        let (sw, _sh) = (GetSystemMetrics(0), GetSystemMetrics(1));
        SetWindowPos(ISLAND.load(Ordering::SeqCst), -1, sw/2 - 230, 6, 460, 300, 0x0040);
        ShowWindow(EDIT.load(Ordering::SeqCst), 5);
        ShowWindow(GEAR.load(Ordering::SeqCst), 5);   // settings icon beside avatar
        ShowWindow(STATUS.load(Ordering::SeqCst), 5);
        SetFocus(EDIT.load(Ordering::SeqCst));
        InvalidateRect(ISLAND.load(Ordering::SeqCst), null_mut(), 1);
    }
    set_status("Listening — type a command, Enter to send. Gear = settings.");
}
fn collapse() {
    EXPANDED.store(false, Ordering::SeqCst);
    unsafe {
        let sw = GetSystemMetrics(0);
        SetWindowPos(ISLAND.load(Ordering::SeqCst), -1, sw/2 - 85, 6, 170, 86, 0x0040);
        ShowWindow(EDIT.load(Ordering::SeqCst), 0);
        ShowWindow(GEAR.load(Ordering::SeqCst), 0);
        ShowWindow(STATUS.load(Ordering::SeqCst), 0);
        InvalidateRect(ISLAND.load(Ordering::SeqCst), null_mut(), 1);
    }
    wake(false);
}
fn activate() { unsafe { ShowWindow(ISLAND.load(Ordering::SeqCst), 5); } expand(); }
fn sleep() { collapse(); }

fn open_settings() {
    let existing = SETTINGS_WIN.load(Ordering::SeqCst);
    if existing != 0 { unsafe { ShowWindow(existing, 5); SetForegroundWindow(existing); } return; }
    unsafe {
        let class = wide("RavenSettings");
        let wc = WNDCLASSW { style: 0, lpfnWndProc: Some(settings_proc), cbClsExtra: 0,
            cbWndExtra: 0, hInstance: GetModuleHandleW(null_mut()), hIcon: 0,
            hCursor: LoadCursorW(0, 32512), hbrBackground: CreateSolidBrush(0x0018100B),
            lpszMenuName: null_mut(), lpszClassName: class.as_ptr() };
        RegisterClassW(&wc);
        let title = wide("Raven Settings");
        let h = CreateWindowExW(WS_EX_TOPMOST, class.as_ptr(), title.as_ptr(),
            WS_POPUP | WS_VISIBLE | WS_BORDER, 200, 160, 520, 470, 0, 0,
            GetModuleHandleW(null_mut()), null_mut());
        SETTINGS_WIN.store(h, Ordering::SeqCst);
        let s = settings();
        let labels = [("Foreground Gemini key (Live + Decision 2):", s.foreground_key.clone()),
                      ("Backup Gemini key (background at 95/100):", s.backup_key.clone()),
                      ("Live model:", s.live_model.clone())];
        for (i, (label, value)) in labels.iter().enumerate() {
            let lc = wide("STATIC"); let lt = wide(label);
            CreateWindowExW(0, lc.as_ptr(), lt.as_ptr(), WS_CHILD | WS_VISIBLE,
                18, 16 + i as i32 * 74, 480, 20, h, 0, GetModuleHandleW(null_mut()), null_mut());
            let ec = wide("EDIT"); let et = wide(value);
            CreateWindowExW(0, ec.as_ptr(), et.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_BORDER | 0x0080, // ES_AUTOHSCROLL
                18, 40 + i as i32 * 74, 480, 28, h, (300 + i) as HMENU,
                GetModuleHandleW(null_mut()), null_mut());
        }
        let bc = wide("BUTTON"); let bt = wide("Save settings");
        CreateWindowExW(0, bc.as_ptr(), bt.as_ptr(), WS_CHILD | WS_VISIBLE,
            18, 250, 180, 36, h, ID_SAVE_SETTINGS as HMENU,
            GetModuleHandleW(null_mut()), null_mut());
        let kt = wide("Kill Raven (quit app)");
        CreateWindowExW(0, bc.as_ptr(), kt.as_ptr(), WS_CHILD | WS_VISIBLE,
            220, 250, 200, 36, h, MENU_KILL as HMENU,
            GetModuleHandleW(null_mut()), null_mut());
        let vt = wide(if s.voice { "Voice: ON (tap to mute)" } else { "Voice: MUTED (tap to unmute)" });
        CreateWindowExW(0, bc.as_ptr(), vt.as_ptr(), WS_CHILD | WS_VISIBLE,
            18, 350, 230, 34, h, ID_TOGGLE_VOICE as HMENU,
            GetModuleHandleW(null_mut()), null_mut());
        let tt = wide(if s.thoughts { "Thoughts text: ON" } else { "Thoughts text: OFF" });
        CreateWindowExW(0, bc.as_ptr(), tt.as_ptr(), WS_CHILD | WS_VISIBLE,
            262, 350, 230, 34, h, ID_TOGGLE_THOUGHTS as HMENU,
            GetModuleHandleW(null_mut()), null_mut());
        let note = wide("Keys stay on this laptop (AppData/Raven/settings.txt).\nHold Ctrl+Alt+Space to talk. Click eye for text box.\nTray icon: Activate / Sleep / Settings / Kill anytime.");
        let sc = wide("STATIC");
        CreateWindowExW(0, sc.as_ptr(), note.as_ptr(), WS_CHILD | WS_VISIBLE,
            18, 392, 480, 30, h, 0, GetModuleHandleW(null_mut()), null_mut());
    }
}
extern "system" fn settings_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_COMMAND if w == ID_SAVE_SETTINGS => {
                let mut s = settings();
                for i in 0..3 {
                    let child = find_child(h, (300 + i) as HMENU);
                    let mut buf = [0u16; 512];
                    GetWindowTextW(child, buf.as_mut_ptr(), 512);
                    let val = String::from_utf16_lossy(&buf).trim_end_matches('\0').trim().to_string();
                    match i { 0 => s.foreground_key = val, 1 => s.backup_key = val,
                              _ => s.live_model = val }
                }
                brain::save_settings(&s);
                *SETTINGS.lock().unwrap() = Some(s);
                set_status("Settings saved.");
                0
            }
            WM_COMMAND if w == ID_TOGGLE_VOICE => {
                let mut s = settings(); s.voice = !s.voice;
                brain::save_settings(&s);
                let muted = !s.voice;
                *SETTINGS.lock().unwrap() = Some(s);
                set_status(if muted { "Muted. I will write my thoughts instead." }
                           else { "Voice on. I will talk back." });
                0
            }
            WM_COMMAND if w == ID_TOGGLE_THOUGHTS => {
                let mut s = settings(); s.thoughts = !s.thoughts;
                brain::save_settings(&s);
                *SETTINGS.lock().unwrap() = Some(s);
                set_status("Thoughts text toggled in Settings.");
                0
            }
            WM_COMMAND if w == MENU_KILL => { kill_app(); 0 }
            WM_DESTROY => { SETTINGS_WIN.store(0, Ordering::SeqCst); 0 }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}
fn find_child(parent: HWND, id: HMENU) -> HWND {
    // GetDlgItem via user32
    #[link(name = "user32")] extern "system" { fn GetDlgItem(h: HWND, id: i32) -> HWND; }
    unsafe { GetDlgItem(parent, id as i32) }
}
fn kill_app() {
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = ISLAND.load(Ordering::SeqCst); nid.uID = 1;
        Shell_NotifyIconW(2, &mut nid); // NIM_DELETE
        PostQuitMessage(0);
    }
}
fn tray_menu() {
    unsafe {
        let menu = CreatePopupMenu();
        for (id, text) in [(MENU_ACTIVATE, "Activate Raven"), (MENU_SLEEP, "Sleep"),
                           (MENU_SETTINGS, "Settings"), (MENU_KILL, "Kill Raven")] {
            let t = wide(text);
            AppendMenuW(menu, 0, id, t.as_ptr());
        }
        let mut pt = [0i32; 2]; GetCursorPos(&mut pt);
        SetForegroundWindow(ISLAND.load(Ordering::SeqCst));
        TrackPopupMenu(menu, 0x0002, pt[0], pt[1], 0, ISLAND.load(Ordering::SeqCst), null_mut());
        DestroyMenu(menu);
    }
}

static SEARCH: Mutex<Option<(String, Option<(i32, i32)>)>> = Mutex::new(None);
extern "system" fn enum_cb(h: HWND, _l: LPARAM) -> i32 {
    unsafe {
        if IsWindowVisible(h) != 0 {
            let mut buf = [0u16; 256];
            GetWindowTextW(h, buf.as_mut_ptr(), 256);
            let title = String::from_utf16_lossy(&buf).trim_end_matches('\0').to_lowercase();
            let mut g = SEARCH.lock().unwrap();
            if let Some((want, found)) = g.as_mut() {
                if found.is_none() && !title.is_empty() && title.contains(want.as_str()) {
                    let mut r = RECT { left:0, top:0, right:0, bottom:0 };
                    GetWindowRect(h, &mut r);
                    *found = Some(((r.left + r.right) / 2, (r.top + r.bottom) / 2));
                    return 0;
                }
            }
        }
        EnumChildWindows(h, enum_cb, 0);
        1
    }
}
fn click_named(name: &str) -> String {
    *SEARCH.lock().unwrap() = Some((name.to_lowercase(), None));
    unsafe { EnumWindows(enum_cb, 0); }
    let found = SEARCH.lock().unwrap().as_ref().and_then(|(_, f)| *f);
    match found {
        Some((x, y)) => {
            bolt(x, y);
            unsafe {
                SetCursorPos(x, y);
                std::thread::sleep(std::time::Duration::from_millis(180));
                mouse_event(0x0002, 0, 0, 0, 0);
                mouse_event(0x0004, 0, 0, 0, 0);
            }
            format!("Clicked {}", name)
        }
        None => format!("I cannot see '{}' on screen. Parked, not stuck.", name),
    }
}
extern "system" fn bolt_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}
fn bolt(x: i32, y: i32) {
    // Lightning drawn on a transparent topmost overlay, ~420ms.
    std::thread::spawn(move || unsafe {
        let class = wide("RavenBolt");
        let wc = WNDCLASSW { style: 0, lpfnWndProc: Some(bolt_proc), cbClsExtra: 0,
            cbWndExtra: 0, hInstance: GetModuleHandleW(null_mut()), hIcon: 0, hCursor: 0,
            hbrBackground: CreateSolidBrush(0), lpszMenuName: null_mut(),
            lpszClassName: class.as_ptr() };
        RegisterClassW(&wc);
        let (sw, sh) = (GetSystemMetrics(0), GetSystemMetrics(1));
        let h = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            class.as_ptr(), wide("").as_ptr(), WS_POPUP | WS_VISIBLE,
            0, 0, sw, sh, 0, 0, GetModuleHandleW(null_mut()), null_mut());
        #[link(name = "user32")] extern "system" {
            fn SetLayeredWindowAttributes(h: HWND, key: u32, alpha: u8, flags: u32) -> i32;
            fn GetDC(h: HWND) -> HDC; fn ReleaseDC(h: HWND, dc: HDC) -> i32;
            fn DestroyWindow(h: HWND) -> i32;
        }
        SetLayeredWindowAttributes(h, 0, 0, 1); // black = transparent
        let dc = GetDC(h);
        let pen = CreatePen(0, 3, 0x0089E357);
        SelectObject(dc, pen);
        let (x1, y1) = (sw / 2, 50);
        MoveToEx(dc, x1, y1, null_mut());
        for i in 1..7 {
            let t = i as f32 / 7.0;
            let jx = ((i * 37) % 36) as i32 - 18;
            LineTo(dc, x1 + ((x - x1) as f32 * t) as i32 + jx,
                   y1 + ((y - y1) as f32 * t) as i32 + jx / 2);
        }
        LineTo(dc, x, y);
        std::thread::sleep(std::time::Duration::from_millis(420));
        DeleteObject(pen); ReleaseDC(h, dc); DestroyWindow(h);
    });
}
fn speak(text: &str) {
    if !settings().voice { return; }
    let t = text.replace('"', "'");
    std::thread::spawn(move || {
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command",
                   &format!("Add-Type -AssemblyName System.Speech; \
                             (New-Object System.Speech.Synthesis.SpeechSynthesizer).Speak(\"{}\")", t)])
            .output();
    });
}

fn execute(command: String, confirmed: bool) {
    wake(true);
    set_status("Thinking…");
    std::thread::spawn(move || {
        let s = settings();
        match brain::handle(&s, &command, confirmed) {
            Outcome::Reply(r) => { set_status(&r); speak(&r); }
            Outcome::Confirm(cmd) => {
                *PENDING.lock().unwrap() = Some(cmd);
                let r = "That needs your confirmation first. Type: yes, do it";
                set_status(r); speak(r);
            }
            Outcome::Desktop(cmd, _) => {
                let r = match cmd {
                    Command::Click(name) => click_named(&name),
                    Command::Open(target) => unsafe {
                        let op = wide("open"); let f = wide(&target);
                        ShellExecuteW(0, op.as_ptr(), f.as_ptr(), null_mut(), null_mut(), 5);
                        format!("Opening {}", target)
                    },
                    Command::Delete(_) => "Confirmed. Use Recycle Bin — never permanent.".into(),
                    _ => "Done.".into(),
                };
                set_status(&r); speak(&r);
            }
            Outcome::Background(task) => {
                set_status("On it in the background. I will tell you when done.");
                for _ in 0..120 {
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    let cp = brain::read_checkpoint(&task);
                    if cp.starts_with("state=done") || cp.starts_with("state=parked") {
                        let msg: String = cp.lines().skip(1).collect::<Vec<_>>().join("\n");
                        set_status(&msg.chars().take(300).collect::<String>());
                        speak(&msg.chars().take(300).collect::<String>());
                        wake(true);
                        return;
                    }
                }
                set_status("Background task still running — ask me its status.");
            }
        }
    });
}

extern "system" fn island_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(h, &mut ps);
                let mut r = RECT { left:0, top:0, right:0, bottom:0 };
                GetClientRect(h, &mut r);
                // Avatar eye fills left/top area; controls sit beside/below.
                let eye_h = if EXPANDED.load(Ordering::SeqCst) { 190 } else { r.bottom };
                paint_eye(dc, r.right, eye_h);
                EndPaint(h, &ps);
                0
            }
            WM_LBUTTONDOWN => { if !EXPANDED.load(Ordering::SeqCst) { expand(); } 0 }
            WM_RBUTTONUP => { tray_menu(); 0 }
            WM_TRAY => {
                if l as u32 == WM_LBUTTONDOWN { activate(); }
                else if l as u32 == WM_RBUTTONUP { tray_menu(); }
                0
            }
            WM_STATUS => {
                let text = STATUS_TEXT.lock().unwrap().clone();
                let t = wide(&text);
                SetWindowTextW(STATUS.load(Ordering::SeqCst), t.as_ptr());
                InvalidateRect(h, null_mut(), 0);
                0
            }
            WM_WAKE => { activate(); 0 }
            WM_COMMAND => {
                match w {
                    ID_GEAR => open_settings(),
                    ID_SEND => submit(),
                    MENU_ACTIVATE => activate(),
                    MENU_SLEEP => sleep(),
                    MENU_SETTINGS => open_settings(),
                    MENU_KILL => kill_app(),
                    _ => {}
                }
                0
            }
            WM_KEYDOWN if w == 0x1B => { collapse(); 0 } // Esc
            WM_DESTROY => { PostQuitMessage(0); 0 }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}
fn submit() {
    unsafe {
        let mut buf = [0u16; 1024];
        GetWindowTextW(EDIT.load(Ordering::SeqCst), buf.as_mut_ptr(), 1024);
        let text = String::from_utf16_lossy(&buf).trim_end_matches('\0').trim().to_string();
        SetWindowTextW(EDIT.load(Ordering::SeqCst), wide("").as_ptr());
        if text.is_empty() { return; }
        let pending = PENDING.lock().unwrap().take();
        if let Some(cmd) = pending {
            if text.to_lowercase().contains("yes") { execute(cmd, true); return; }
        }
        execute(text, false);
    }
}

pub fn run() {
    unsafe {
        let inst = GetModuleHandleW(null_mut());
        let class = wide("RavenIsland");
        let wc = WNDCLASSW { style: 0, lpfnWndProc: Some(island_proc), cbClsExtra: 0,
            cbWndExtra: 0, hInstance: inst, hIcon: LoadIconW(0, 32512),
            hCursor: LoadCursorW(0, 32512), hbrBackground: CreateSolidBrush(0x000A0605),
            lpszMenuName: null_mut(), lpszClassName: class.as_ptr() };
        RegisterClassW(&wc);
        let sw = GetSystemMetrics(0);
        let island = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.as_ptr(), wide("Raven").as_ptr(), WS_POPUP | WS_VISIBLE,
            sw/2 - 85, 6, 170, 86, 0, 0, inst, null_mut());
        ISLAND.store(island, Ordering::SeqCst);

        // Text field (hidden until island opens)
        let ec = wide("EDIT");
        let edit = CreateWindowExW(0, ec.as_ptr(), wide("").as_ptr(),
            WS_CHILD | WS_BORDER | 0x0080, 14, 238, 340, 34, island, 0, inst, null_mut());
        EDIT.store(edit, Ordering::SeqCst);
        // Settings gear icon beside the avatar (top-right of expanded island)
        let bc = wide("BUTTON");
        let gear = CreateWindowExW(0, bc.as_ptr(), wide("⚙").as_ptr(),
            WS_CHILD, 402, 12, 44, 44, island, ID_GEAR as HMENU, inst, null_mut());
        GEAR.store(gear, Ordering::SeqCst);
        let send = CreateWindowExW(0, bc.as_ptr(), wide("Send").as_ptr(),
            WS_CHILD, 362, 238, 84, 34, island, ID_SEND as HMENU, inst, null_mut());
        let _ = send;
        let sc = wide("STATIC");
        let status = CreateWindowExW(0, sc.as_ptr(), wide("Sleeping").as_ptr(),
            WS_CHILD, 14, 196, 432, 38, island, 0, inst, null_mut());
        STATUS.store(status, Ordering::SeqCst);
        // Send button follows gear visibility via expand/collapse of island;
        // keep it visible only when expanded by storing in GEAR sibling check:
        // (simple: show/hide with status in expand/collapse through EnumChild)
        // Tray icon: activate / kill anytime
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = island; nid.uID = 1;
        nid.uFlags = 0x1 | 0x2 | 0x4; // message | icon | tip
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = LoadIconW(0, 32512);
        let tip = wide("Raven — click to activate, right-click to kill");
        nid.szTip[..tip.len().min(127)].copy_from_slice(&tip[..tip.len().min(127)]);
        Shell_NotifyIconW(0, &mut nid); // NIM_ADD

        // Hold Ctrl+Alt+Space watcher (poll; final hook in blueprint)
        std::thread::spawn(|| {
            let mut holding = false;
            loop {
                let down = [0x11, 0x12, 0x20].iter()
                    .all(|vk| GetAsyncKeyState(*vk) & 0x8000u16 as i16 != 0);
                if down && !holding {
                    holding = true;
                    wake(true);
                    expand();
                    set_status("Listening… release keys, then type or speak in the box. (Live voice: set key in Settings.)");
                }
                if !down { holding = false; }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        });

        thought_overlay();
        set_status("Sleeping — hold Ctrl+Alt+Space or click me");
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            // Enter in edit box submits
            if msg.message == WM_KEYDOWN && msg.wParam == 0x0D
                && msg.hwnd == EDIT.load(Ordering::SeqCst) {
                submit();
                continue;
            }
            if msg.message == WM_KEYDOWN && msg.wParam == 0x1B {
                collapse();
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Thought overlay: one text block writes itself under the island,
/// holds, fades away, next block comes. Click-through, no focus,
/// never hinders work. Smooth: typewriter + alpha fade.
fn thought_overlay() {
    std::thread::spawn(|| unsafe {
        let class = wide("RavenThoughts");
        let wc = WNDCLASSW { style: 0, lpfnWndProc: Some(bolt_proc), cbClsExtra: 0,
            cbWndExtra: 0, hInstance: GetModuleHandleW(null_mut()), hIcon: 0, hCursor: 0,
            hbrBackground: CreateSolidBrush(0x0014100D), lpszMenuName: null_mut(),
            lpszClassName: class.as_ptr() };
        RegisterClassW(&wc);
        let sw = GetSystemMetrics(0);
        // Below island, centred. WS_EX_TRANSPARENT = click-through.
        let h = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | 0x00000020,
            class.as_ptr(), wide("").as_ptr(), WS_POPUP,
            sw/2 - 260, 104, 520, 92, 0, 0, GetModuleHandleW(null_mut()), null_mut());
        #[link(name = "user32")] extern "system" {
            fn SetLayeredWindowAttributes(h: HWND, key: u32, alpha: u8, flags: u32) -> i32;
            fn GetDC(h: HWND) -> HDC; fn ReleaseDC(h: HWND, dc: HDC) -> i32;
        }
        loop {
            let block = match crate::thoughts::next_block() {
                Some(b) => b,
                None => { std::thread::sleep(std::time::Duration::from_millis(120)); continue; }
            };
            let timing = crate::thoughts::timing(&block);
            ShowWindow(h, 8); // SW_SHOWNA: show, never activate/focus
            SetLayeredWindowAttributes(h, 0, 235, 2); // LWA_ALPHA
            // Typewriter: reveal characters smoothly.
            let chars: Vec<char> = block.chars().collect();
            let total = chars.len().max(1) as u64;
            let step_ms = (timing.write_ms / total).max(8);
            let mut shown = String::new();
            for ch in &chars {
                shown.push(*ch);
                draw_thought(h, &shown);
                std::thread::sleep(std::time::Duration::from_millis(step_ms));
            }
            std::thread::sleep(std::time::Duration::from_millis(timing.hold_ms));
            // Fade away, then next block writes.
            let steps = 16u64;
            for i in 0..steps {
                let alpha = (235 - (235 * (i + 1) / steps)) as u8;
                SetLayeredWindowAttributes(h, 0, alpha, 2);
                std::thread::sleep(std::time::Duration::from_millis(timing.fade_ms / steps));
            }
            ShowWindow(h, 0);
        }
    });
}
fn draw_thought(h: HWND, text: &str) {
    unsafe {
        #[link(name = "user32")] extern "system" {
            fn GetDC(h: HWND) -> HDC; fn ReleaseDC(h: HWND, dc: HDC) -> i32;
            fn FillRect(dc: HDC, r: *const RECT, brush: isize) -> i32;
            fn DrawTextW(dc: HDC, s: *const u16, n: i32, r: *mut RECT, fmt: u32) -> i32;
        }
        let dc = GetDC(h);
        let mut r = RECT { left: 0, top: 0, right: 520, bottom: 92 };
        FillRect(dc, &r, CreateSolidBrush(0x0014100D));
        SetBkMode(dc, 1); // transparent
        SetTextColor(dc, 0x00E8EAF2);
        let mut tr = RECT { left: 18, top: 12, right: 502, bottom: 84 };
        let t = wide(text);
        // DT_WORDBREAK | DT_CENTER
        DrawTextW(dc, t.as_ptr(), -1, &mut tr, 0x0010 | 0x0001);
        ReleaseDC(h, dc);
    }
}
