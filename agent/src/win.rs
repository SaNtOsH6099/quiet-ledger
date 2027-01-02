#![allow(
    non_snake_case,
    non_camel_case_types,
    non_upper_case_globals,
    dead_code,
    unused_imports
)]

use crate::brain::{self, Outcome, Settings};
use crate::core::Command;
use crate::thoughts;

use std::ffi::OsStr;
use std::mem;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::process::Command as ProcCommand;
use std::ptr;
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::Instant;

// ---------------------------------------------------------------------------
// Minimal Raw Win32 FFI (zero external crates)
// ---------------------------------------------------------------------------

type BOOL = i32;
type BYTE = u8;
type WORD = u16;
type DWORD = u32;
type UINT = u32;
type LONG = i32;
type WPARAM = usize;
type LPARAM = isize;
type LRESULT = isize;
type ATOM = u16;
type COLORREF = u32;
type HANDLE = *mut core::ffi::c_void;
type HWND = HANDLE;
type HINSTANCE = HANDLE;
type HMODULE = HANDLE;
type HICON = HANDLE;
type HCURSOR = HANDLE;
type HBRUSH = HANDLE;
type HMENU = HANDLE;
type HDC = HANDLE;
type HBITMAP = HANDLE;
type HFONT = HANDLE;
type HGDIOBJ = HANDLE;
type HGLOBAL = HANDLE;
type WNDPROC = Option<unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT>;

const TRUE: BOOL = 1;
const FALSE: BOOL = 0;

const WS_POPUP: DWORD = 0x8000_0000;
const WS_VISIBLE: DWORD = 0x1000_0000;

const WS_EX_TOPMOST: DWORD = 0x0000_0008;
const WS_EX_TRANSPARENT: DWORD = 0x0000_0020;
const WS_EX_TOOLWINDOW: DWORD = 0x0000_0080;
const WS_EX_LAYERED: DWORD = 0x0008_0000;
const WS_EX_NOACTIVATE: DWORD = 0x0800_0000;

const SW_HIDE: i32 = 0;
const SW_SHOW: i32 = 5;
const SW_SHOWNA: i32 = 8;

const SWP_NOSIZE: UINT = 0x0001;
const SWP_NOMOVE: UINT = 0x0002;
const SWP_NOZORDER: UINT = 0x0004;
const SWP_NOACTIVATE: UINT = 0x0010;
const SWP_SHOWWINDOW: UINT = 0x0040;
const HWND_TOPMOST: HWND = -1isize as HWND;

const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;

const ULW_ALPHA: DWORD = 0x0000_0002;
const AC_SRC_OVER: BYTE = 0x00;
const AC_SRC_ALPHA: BYTE = 0x01;
const BI_RGB: DWORD = 0;
const DIB_RGB_COLORS: UINT = 0;

const TRANSPARENT: i32 = 1;
const FW_NORMAL: i32 = 400;
const FW_MEDIUM: i32 = 500;
const FW_SEMIBOLD: i32 = 600;
const FW_BOLD: i32 = 700;
const DEFAULT_CHARSET: DWORD = 1;
const OUT_DEFAULT_PRECIS: DWORD = 0;
const CLIP_DEFAULT_PRECIS: DWORD = 0;
const ANTIALIASED_QUALITY: DWORD = 4;
const DEFAULT_PITCH: DWORD = 0;
const FF_SWISS: DWORD = 0x20;

const DT_LEFT: UINT = 0x0000_0000;
const DT_CENTER: UINT = 0x0000_0001;
const DT_VCENTER: UINT = 0x0000_0004;
const DT_WORDBREAK: UINT = 0x0000_0010;
const DT_SINGLELINE: UINT = 0x0000_0020;
const DT_CALCRECT: UINT = 0x0000_0400;
const DT_NOPREFIX: UINT = 0x0000_0800;
const DT_END_ELLIPSIS: UINT = 0x0000_8000;

const WM_DESTROY: UINT = 0x0002;
const WM_ACTIVATE: UINT = 0x0006;
const WM_CLOSE: UINT = 0x0010;
const WM_QUIT: UINT = 0x0012;
const WM_SETCURSOR: UINT = 0x0020;
const WM_KEYDOWN: UINT = 0x0100;
const WM_KEYUP: UINT = 0x0101;
const WM_CHAR: UINT = 0x0102;
const WM_TIMER: UINT = 0x0113;
const WM_MOUSEMOVE: UINT = 0x0200;
const WM_LBUTTONDOWN: UINT = 0x0201;
const WM_LBUTTONUP: UINT = 0x0202;
const WM_RBUTTONUP: UINT = 0x0205;
const WM_HOTKEY: UINT = 0x0312;
const WM_APP: UINT = 0x8000;
const WM_APP_TRAY: UINT = WM_APP + 1;
const WM_APP_STATUS: UINT = WM_APP + 2;
const WM_APP_RESULT: UINT = WM_APP + 3;
const WM_APP_SHOW_SETTINGS: UINT = WM_APP + 4;
const WM_APP_KILL: UINT = WM_APP + 5;

const WA_INACTIVE: usize = 0;

const VK_BACK: WPARAM = 0x08;
const VK_TAB: WPARAM = 0x09;
const VK_RETURN: WPARAM = 0x0D;
const VK_CONTROL: i32 = 0x11;
const VK_MENU: i32 = 0x12;
const VK_ESCAPE: WPARAM = 0x1B;
const VK_SPACE: i32 = 0x20;
const VK_END: WPARAM = 0x23;
const VK_HOME: WPARAM = 0x24;
const VK_LEFT: WPARAM = 0x25;
const VK_RIGHT: WPARAM = 0x27;
const VK_DELETE: WPARAM = 0x2E;

const MOD_ALT: UINT = 0x0001;
const MOD_CONTROL: UINT = 0x0002;
const MOD_NOREPEAT: UINT = 0x4000;

const NIM_ADD: DWORD = 0x0000_0000;
const NIM_MODIFY: DWORD = 0x0000_0001;
const NIM_DELETE: DWORD = 0x0000_0002;
const NIF_MESSAGE: UINT = 0x0000_0001;
const NIF_ICON: UINT = 0x0000_0002;
const NIF_TIP: UINT = 0x0000_0004;

const MF_STRING: UINT = 0x0000_0000;
const MF_SEPARATOR: UINT = 0x0000_0800;
const TPM_RIGHTBUTTON: UINT = 0x0002;
const TPM_RETURNCMD: UINT = 0x0100;
const TPM_NONOTIFY: UINT = 0x0080;

const IDC_ARROW: *const u16 = 32512 as *const u16;
const IDC_IBEAM: *const u16 = 32513 as *const u16;
const IDC_HAND: *const u16 = 32649 as *const u16;

const CF_UNICODETEXT: UINT = 13;
const GMEM_MOVEABLE: UINT = 0x0002;
const CREATE_NO_WINDOW: DWORD = 0x0800_0000;

const HOTKEY_ID: i32 = 1001;
const TIMER_FRAME: usize = 1;
const TIMER_THOUGHT: usize = 2;

const MENU_ACTIVATE: usize = 1;
const MENU_SLEEP: usize = 2;
const MENU_SETTINGS: usize = 3;
const MENU_KILL: usize = 4;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct POINT {
    x: LONG,
    y: LONG,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SIZE {
    cx: LONG,
    cy: LONG,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RECT {
    left: LONG,
    top: LONG,
    right: LONG,
    bottom: LONG,
}

#[repr(C)]
struct WNDCLASSEXW {
    cbSize: UINT,
    style: UINT,
    lpfnWndProc: WNDPROC,
    cbClsExtra: i32,
    cbWndExtra: i32,
    hInstance: HINSTANCE,
    hIcon: HICON,
    hCursor: HCURSOR,
    hbrBackground: HBRUSH,
    lpszMenuName: *const u16,
    lpszClassName: *const u16,
    hIconSm: HICON,
}

#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: UINT,
    wParam: WPARAM,
    lParam: LPARAM,
    time: DWORD,
    pt: POINT,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct BLENDFUNCTION {
    BlendOp: BYTE,
    BlendFlags: BYTE,
    SourceConstantAlpha: BYTE,
    AlphaFormat: BYTE,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct BITMAPINFOHEADER {
    biSize: DWORD,
    biWidth: LONG,
    biHeight: LONG,
    biPlanes: WORD,
    biBitCount: WORD,
    biCompression: DWORD,
    biSizeImage: DWORD,
    biXPelsPerMeter: LONG,
    biYPelsPerMeter: LONG,
    biClrUsed: DWORD,
    biClrImportant: DWORD,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RGBQUAD {
    rgbBlue: BYTE,
    rgbGreen: BYTE,
    rgbRed: BYTE,
    rgbReserved: BYTE,
}

#[repr(C)]
struct BITMAPINFO {
    bmiHeader: BITMAPINFOHEADER,
    bmiColors: [RGBQUAD; 1],
}

#[repr(C)]
struct ICONINFO {
    fIcon: BOOL,
    xHotspot: DWORD,
    yHotspot: DWORD,
    hbmMask: HBITMAP,
    hbmColor: HBITMAP,
}

#[repr(C)]
struct GUID {
    Data1: u32,
    Data2: u16,
    Data3: u16,
    Data4: [u8; 8],
}

#[repr(C)]
struct NOTIFYICONDATAW {
    cbSize: DWORD,
    hWnd: HWND,
    uID: UINT,
    uFlags: UINT,
    uCallbackMessage: UINT,
    hIcon: HICON,
    szTip: [u16; 128],
    dwState: DWORD,
    dwStateMask: DWORD,
    szInfo: [u16; 256],
    uTimeoutOrVersion: UINT,
    szInfoTitle: [u16; 64],
    dwInfoFlags: DWORD,
    guidItem: GUID,
    hBalloonIcon: HICON,
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassExW(lpWndClass: *const WNDCLASSEXW) -> ATOM;
    fn CreateWindowExW(
        dwExStyle: DWORD,
        lpClassName: *const u16,
        lpWindowName: *const u16,
        dwStyle: DWORD,
        x: i32,
        y: i32,
        nWidth: i32,
        nHeight: i32,
        hWndParent: HWND,
        hMenu: HMENU,
        hInstance: HINSTANCE,
        lpParam: *mut core::ffi::c_void,
    ) -> HWND;
    fn DefWindowProcW(hWnd: HWND, Msg: UINT, wParam: WPARAM, lParam: LPARAM) -> LRESULT;
    fn DestroyWindow(hWnd: HWND) -> BOOL;
    fn ShowWindow(hWnd: HWND, nCmdShow: i32) -> BOOL;
    fn UpdateLayeredWindow(
        hWnd: HWND,
        hdcDst: HDC,
        pptDst: *const POINT,
        psize: *const SIZE,
        hdcSrc: HDC,
        pptSrc: *const POINT,
        crKey: COLORREF,
        pblend: *const BLENDFUNCTION,
        dwFlags: DWORD,
    ) -> BOOL;
    fn SetWindowPos(
        hWnd: HWND,
        hWndInsertAfter: HWND,
        X: i32,
        Y: i32,
        cx: i32,
        cy: i32,
        uFlags: UINT,
    ) -> BOOL;
    fn GetWindowRect(hWnd: HWND, lpRect: *mut RECT) -> BOOL;
    fn SetTimer(hWnd: HWND, nIDEvent: usize, uElapse: UINT, lpTimerFunc: *const ()) -> usize;
    fn KillTimer(hWnd: HWND, uIDEvent: usize) -> BOOL;
    fn GetMessageW(lpMsg: *mut MSG, hWnd: HWND, wMsgFilterMin: UINT, wMsgFilterMax: UINT) -> BOOL;
    fn TranslateMessage(lpMsg: *const MSG) -> BOOL;
    fn DispatchMessageW(lpMsg: *const MSG) -> LRESULT;
    fn PostQuitMessage(nExitCode: i32);
    fn PostMessageW(hWnd: HWND, Msg: UINT, wParam: WPARAM, lParam: LPARAM) -> BOOL;
    fn LoadCursorW(hInstance: HINSTANCE, lpCursorName: *const u16) -> HCURSOR;
    fn SetCursor(hCursor: HCURSOR) -> HCURSOR;
    fn SetForegroundWindow(hWnd: HWND) -> BOOL;
    fn GetSystemMetrics(nIndex: i32) -> i32;
    fn RegisterHotKey(hWnd: HWND, id: i32, fsModifiers: UINT, vk: UINT) -> BOOL;
    fn UnregisterHotKey(hWnd: HWND, id: i32) -> BOOL;
    fn GetAsyncKeyState(vKey: i32) -> i16;
    fn GetKeyState(nVirtKey: i32) -> i16;
    fn CreatePopupMenu() -> HMENU;
    fn AppendMenuW(hMenu: HMENU, uFlags: UINT, uIDNewItem: usize, lpNewItem: *const u16) -> BOOL;
    fn TrackPopupMenu(
        hMenu: HMENU,
        uFlags: UINT,
        x: i32,
        y: i32,
        nReserved: i32,
        hWnd: HWND,
        prcRect: *const RECT,
    ) -> i32;
    fn DestroyMenu(hMenu: HMENU) -> BOOL;
    fn GetCursorPos(lpPoint: *mut POINT) -> BOOL;
    fn SetCapture(hWnd: HWND) -> HWND;
    fn ReleaseCapture() -> BOOL;
    fn OpenClipboard(hWndNewOwner: HWND) -> BOOL;
    fn CloseClipboard() -> BOOL;
    fn EmptyClipboard() -> BOOL;
    fn GetClipboardData(uFormat: UINT) -> HANDLE;
    fn SetClipboardData(uFormat: UINT, hMem: HANDLE) -> HANDLE;
    fn SetProcessDPIAware() -> BOOL;
    fn IsWindowVisible(hWnd: HWND) -> BOOL;
    fn CreateIconIndirect(piconinfo: *const ICONINFO) -> HICON;
    fn DestroyIcon(hIcon: HICON) -> BOOL;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: HDC) -> HDC;
    fn DeleteDC(hdc: HDC) -> BOOL;
    fn CreateDIBSection(
        hdc: HDC,
        pbmi: *const BITMAPINFO,
        usage: UINT,
        ppvBits: *mut *mut core::ffi::c_void,
        hSection: HANDLE,
        offset: DWORD,
    ) -> HBITMAP;
    fn SelectObject(hdc: HDC, h: HGDIOBJ) -> HGDIOBJ;
    fn DeleteObject(ho: HGDIOBJ) -> BOOL;
    fn CreateFontW(
        cHeight: i32,
        cWidth: i32,
        cEscapement: i32,
        cOrientation: i32,
        cWeight: i32,
        bItalic: DWORD,
        bUnderline: DWORD,
        bStrikeOut: DWORD,
        iCharSet: DWORD,
        iOutPrecision: DWORD,
        iClipPrecision: DWORD,
        iQuality: DWORD,
        iPitchAndFamily: DWORD,
        pszFaceName: *const u16,
    ) -> HFONT;
    fn SetBkMode(hdc: HDC, mode: i32) -> i32;
    fn SetBkColor(hdc: HDC, color: COLORREF) -> COLORREF;
    fn SetTextColor(hdc: HDC, color: COLORREF) -> COLORREF;
    fn DrawTextW(
        hdc: HDC,
        lpchText: *const u16,
        cchText: i32,
        lprc: *mut RECT,
        format: UINT,
    ) -> i32;
    fn GdiFlush() -> BOOL;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(lpModuleName: *const u16) -> HMODULE;
    fn GlobalAlloc(uFlags: UINT, dwBytes: usize) -> HGLOBAL;
    fn GlobalLock(hMem: HGLOBAL) -> *mut core::ffi::c_void;
    fn GlobalUnlock(hMem: HGLOBAL) -> BOOL;
}

#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconW(dwMessage: DWORD, lpData: *const NOTIFYICONDATAW) -> BOOL;
}

// ---------------------------------------------------------------------------
// Utility Helpers
// ---------------------------------------------------------------------------

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn loword(lp: LPARAM) -> i16 {
    (lp & 0xFFFF) as i16
}

fn hiword(lp: LPARAM) -> i16 {
    ((lp >> 16) & 0xFFFF) as i16
}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = clamp01((x - edge0) / (edge1 - edge0).max(1e-5));
    t * t * (3.0 - 2.0 * t)
}

fn get_clipboard_text() -> Option<String> {
    unsafe {
        if OpenClipboard(ptr::null_mut()) == 0 {
            return None;
        }
        let h = GetClipboardData(CF_UNICODETEXT);
        let result = if !h.is_null() {
            let p = GlobalLock(h) as *const u16;
            if !p.is_null() {
                let mut len = 0usize;
                while *p.add(len) != 0 && len < 4096 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(p, len);
                let s = String::from_utf16_lossy(slice);
                GlobalUnlock(h);
                Some(s.replace('\r', "").replace('\n', " "))
            } else {
                None
            }
        } else {
            None
        };
        CloseClipboard();
        result
    }
}

fn set_clipboard_text(text: &str) {
    let w = wide(text);
    let bytes = w.len() * mem::size_of::<u16>();
    unsafe {
        if OpenClipboard(ptr::null_mut()) == 0 {
            return;
        }
        EmptyClipboard();
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if !h.is_null() {
            let dst = GlobalLock(h) as *mut u16;
            if !dst.is_null() {
                ptr::copy_nonoverlapping(w.as_ptr(), dst, w.len());
                GlobalUnlock(h);
                SetClipboardData(CF_UNICODETEXT, h);
            }
        }
        CloseClipboard();
    }
}

fn speak_async(text: &str) {
    let clean = text.replace('\'', "''").replace('\n', " ");
    if clean.trim().is_empty() {
        return;
    }
    let script = format!(
        "Add-Type -AssemblyName System.Speech; \
         $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
         $s.Rate = 1; \
         $s.Speak('{}')",
        clean
    );
    thread::spawn(move || {
        let _ = ProcCommand::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    });
}

// ---------------------------------------------------------------------------
// Color & Premultiplied ARGB SDF Canvas (Zero-Crate Vector Renderer)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Rgba {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

impl Rgba {
    const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a,
        }
    }

    const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::rgba(r, g, b, 1.0)
    }

    fn with_alpha(self, a: f32) -> Self {
        Self {
            a: clamp01(self.a * a),
            ..self
        }
    }

    fn lerp(self, other: Self, t: f32) -> Self {
        Self {
            r: lerp(self.r, other.r, t),
            g: lerp(self.g, other.g, t),
            b: lerp(self.b, other.b, t),
            a: lerp(self.a, other.a, t),
        }
    }
}

/// Signed distance to rounded rectangle with independent top and bottom radii.
/// Pass `r_top = 0.0` for a square/flush top edge attached to the screen bezel.
fn sd_rounded_box_tb(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r_top: f32, r_bot: f32) -> f32 {
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let hx = w * 0.5;
    let hy = h * 0.5;
    let lx = px - cx;
    let ly = py - cy;
    let r = (if ly < 0.0 { r_top } else { r_bot }).min(hx).min(hy).max(0.0);
    let qx = lx.abs() - hx + r;
    let qy = ly.abs() - hy + r;
    let out_d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let in_d = qx.max(qy).min(0.0);
    out_d + in_d - r
}

fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = bax * bax + bay * bay;
    let h = if denom > 1e-6 {
        clamp01((pax * bax + pay * bay) / denom)
    } else {
        0.0
    };
    ((pax - bax * h).powi(2) + (pay - bay * h).powi(2)).sqrt()
}

struct FontSet {
    title: HFONT,
    body: HFONT,
    small: HFONT,
    micro: HFONT,
    button: HFONT,
    notch: HFONT,
}

impl FontSet {
    unsafe fn new() -> Self {
        let face = wide("Segoe UI");
        let mk = |h: i32, w: i32| {
            CreateFontW(
                -h,
                0,
                0,
                0,
                w,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                DEFAULT_PITCH | FF_SWISS,
                face.as_ptr(),
            )
        };
        Self {
            title: mk(15, FW_SEMIBOLD),
            body: mk(13, FW_NORMAL),
            small: mk(11, FW_MEDIUM),
            micro: mk(10, FW_SEMIBOLD),
            button: mk(12, FW_SEMIBOLD),
            notch: mk(13, FW_SEMIBOLD),
        }
    }
}

impl Drop for FontSet {
    fn drop(&mut self) {
        unsafe {
            for f in [
                self.title,
                self.body,
                self.small,
                self.micro,
                self.button,
                self.notch,
            ] {
                if !f.is_null() {
                    DeleteObject(f);
                }
            }
        }
    }
}

struct Canvas {
    w: i32,
    h: i32,
    hdc: HDC,
    bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    bits: *mut u32,
    // Offscreen grayscale text mask DC (white on black -> luminance = alpha)
    txt_hdc: HDC,
    txt_bmp: HBITMAP,
    txt_old_bmp: HGDIOBJ,
    txt_bits: *mut u32,
}

impl Canvas {
    unsafe fn new(w: i32, h: i32) -> Self {
        let mk_dib = |w: i32, h: i32| {
            let hdc = CreateCompatibleDC(ptr::null_mut());
            let mut bi: BITMAPINFO = mem::zeroed();
            bi.bmiHeader.biSize = mem::size_of::<BITMAPINFOHEADER>() as DWORD;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h; // top-down
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut core::ffi::c_void = ptr::null_mut();
            let bmp = CreateDIBSection(hdc, &bi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
            let old = SelectObject(hdc, bmp);
            (hdc, bmp, old, bits as *mut u32)
        };
        let (hdc, bmp, old_bmp, bits) = mk_dib(w, h);
        let (txt_hdc, txt_bmp, txt_old_bmp, txt_bits) = mk_dib(w, h);
        SetBkMode(txt_hdc, TRANSPARENT);
        SetBkColor(txt_hdc, 0x0000_0000);
        SetTextColor(txt_hdc, 0x00FF_FFFF);
        Self {
            w,
            h,
            hdc,
            bmp,
            old_bmp,
            bits,
            txt_hdc,
            txt_bmp,
            txt_old_bmp,
            txt_bits,
        }
    }

    fn clear(&mut self) {
        unsafe {
            ptr::write_bytes(self.bits, 0, (self.w * self.h) as usize);
        }
    }

    #[inline(always)]
    fn blend_px(&mut self, x: i32, y: i32, col: Rgba, coverage: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let sa = clamp01(col.a * coverage);
        if sa <= 0.001 {
            return;
        }
        let idx = (y * self.w + x) as usize;
        unsafe {
            let dst = *self.bits.add(idx);
            let da = ((dst >> 24) & 0xFF) as f32 / 255.0;
            let dr = ((dst >> 16) & 0xFF) as f32 / 255.0;
            let dg = ((dst >> 8) & 0xFF) as f32 / 255.0;
            let db = (dst & 0xFF) as f32 / 255.0;

            let inv_sa = 1.0 - sa;
            let oa = sa + da * inv_sa;
            let or = col.r * sa + dr * inv_sa;
            let og = col.g * sa + dg * inv_sa;
            let ob = col.b * sa + db * inv_sa;

            let pa = (clamp01(oa) * 255.0 + 0.5) as u32;
            let pr = (clamp01(or) * 255.0 + 0.5) as u32;
            let pg = (clamp01(og) * 255.0 + 0.5) as u32;
            let pb = (clamp01(ob) * 255.0 + 0.5) as u32;
            *self.bits.add(idx) = (pa << 24) | (pr << 16) | (pg << 8) | pb;
        }
    }

    fn fill_rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, col: Rgba) {
        let x0 = (x - 2.0).floor().max(0.0) as i32;
        let y0 = (y - 2.0).floor().max(0.0) as i32;
        let x1 = (x + w + 2.0).ceil().min(self.w as f32) as i32;
        let y1 = (y + h + 2.0).ceil().min(self.h as f32) as i32;
        for py in y0..y1 {
            let fy = py as f32 + 0.5;
            for px in x0..x1 {
                let fx = px as f32 + 0.5;
                let d = sd_rounded_box_tb(fx, fy, x, y, w, h, r, r);
                let cov = clamp01(0.5 - d);
                if cov > 0.001 {
                    self.blend_px(px, py, col, cov);
                }
            }
        }
    }

    fn stroke_rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, thick: f32, col: Rgba) {
        let pad = thick + 2.0;
        let x0 = (x - pad).floor().max(0.0) as i32;
        let y0 = (y - pad).floor().max(0.0) as i32;
        let x1 = (x + w + pad).ceil().min(self.w as f32) as i32;
        let y1 = (y + h + pad).ceil().min(self.h as f32) as i32;
        let half = thick * 0.5;
        for py in y0..y1 {
            let fy = py as f32 + 0.5;
            for px in x0..x1 {
                let fx = px as f32 + 0.5;
                let d = sd_rounded_box_tb(fx, fy, x, y, w, h, r, r).abs() - half;
                let cov = clamp01(0.5 - d);
                if cov > 0.001 {
                    self.blend_px(px, py, col, cov);
                }
            }
        }
    }

    /// Draws the signature Dynamic Island / camera-cutout notch attached FLUSH at y = 0.
    /// Top edge is completely flat with concave bezel "ears" flaring outward along y = 0.
    fn fill_notch(
        &mut self,
        x: f32,
        w: f32,
        h: f32,
        r_bot: f32,
        ear_r: f32,
        fill: Rgba,
        border: Rgba,
    ) {
        let x0 = (x - ear_r - 2.0).floor().max(0.0) as i32;
        let x1 = (x + w + ear_r + 2.0).ceil().min(self.w as f32) as i32;
        let y1 = (h + 2.0).ceil().min(self.h as f32) as i32;
        for py in 0..y1 {
            let fy = py as f32 + 0.5;
            for px in x0..x1 {
                let fx = px as f32 + 0.5;
                // Main notch body: top flat at y=0 (extend slightly above 0 so top is crisp square)
                let body_d = sd_rounded_box_tb(fx, fy, x, -r_bot, w, h + r_bot, 0.0, r_bot);

                // Smooth concave bezel ears attaching flush to top edge
                let mut ear_d = 1e6f32;
                if ear_r > 0.5 && fy <= ear_r + 1.5 {
                    if fx <= x + 1.0 && fx >= x - ear_r - 1.0 {
                        let c_x = x - ear_r;
                        let c_y = ear_r;
                        let dist_to_c = ((fx - c_x).powi(2) + (fy - c_y).powi(2)).sqrt();
                        if fx >= c_x && fy <= c_y {
                            ear_d = ear_r - dist_to_c;
                        }
                    } else if fx >= x + w - 1.0 && fx <= x + w + ear_r + 1.0 {
                        let c_x = x + w + ear_r;
                        let c_y = ear_r;
                        let dist_to_c = ((fx - c_x).powi(2) + (fy - c_y).powi(2)).sqrt();
                        if fx <= c_x && fy <= c_y {
                            ear_d = ear_r - dist_to_c;
                        }
                    }
                }

                let d = body_d.min(ear_d);
                let cov = clamp01(0.5 - d);
                if cov > 0.001 {
                    self.blend_px(px, py, fill, cov);

                    // Subtle obsidian rim light along sides & bottom (fades out at top edge)
                    if border.a > 0.001 && body_d > -2.0 && body_d < 1.2 {
                        let edge_cov = clamp01(1.0 - (body_d + 0.55).abs() / 0.85);
                        let y_fade = smoothstep(2.0, 14.0, fy);
                        self.blend_px(px, py, border, edge_cov * y_fade * cov);
                    }
                }
            }
        }
    }

    fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, col: Rgba) {
        let x0 = (cx - r - 2.0).floor().max(0.0) as i32;
        let y0 = (cy - r - 2.0).floor().max(0.0) as i32;
        let x1 = (cx + r + 2.0).ceil().min(self.w as f32) as i32;
        let y1 = (cy + r + 2.0).ceil().min(self.h as f32) as i32;
        for py in y0..y1 {
            let dy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let d = (dx * dx + dy * dy).sqrt() - r;
                let cov = clamp01(0.5 - d);
                if cov > 0.001 {
                    self.blend_px(px, py, col, cov);
                }
            }
        }
    }

    fn fill_radial_glow(&mut self, cx: f32, cy: f32, r_inner: f32, r_outer: f32, col: Rgba) {
        let x0 = (cx - r_outer - 1.0).floor().max(0.0) as i32;
        let y0 = (cy - r_outer - 1.0).floor().max(0.0) as i32;
        let x1 = (cx + r_outer + 1.0).ceil().min(self.w as f32) as i32;
        let y1 = (cy + r_outer + 1.0).ceil().min(self.h as f32) as i32;
        let span = (r_outer - r_inner).max(1.0);
        for py in y0..y1 {
            let dy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let d = (dx * dx + dy * dy).sqrt();
                if d < r_outer {
                    let t = clamp01(1.0 - (d - r_inner).max(0.0) / span);
                    let falloff = t * t;
                    self.blend_px(px, py, col, falloff);
                }
            }
        }
    }

    fn stroke_line(&mut self, ax: f32, ay: f32, bx: f32, by: f32, thick: f32, col: Rgba) {
        let pad = thick + 2.0;
        let x0 = (ax.min(bx) - pad).floor().max(0.0) as i32;
        let y0 = (ay.min(by) - pad).floor().max(0.0) as i32;
        let x1 = (ax.max(bx) + pad).ceil().min(self.w as f32) as i32;
        let y1 = (ay.max(by) + pad).ceil().min(self.h as f32) as i32;
        let half = thick * 0.5;
        for py in y0..y1 {
            let fy = py as f32 + 0.5;
            for px in x0..x1 {
                let fx = px as f32 + 0.5;
                let d = sd_segment(fx, fy, ax, ay, bx, by) - half;
                let cov = clamp01(0.5 - d);
                if cov > 0.001 {
                    self.blend_px(px, py, col, cov);
                }
            }
        }
    }

    fn stroke_arc(
        &mut self,
        cx: f32,
        cy: f32,
        r: f32,
        start_rad: f32,
        end_rad: f32,
        thick: f32,
        col: Rgba,
    ) {
        let steps = ((end_rad - start_rad).abs() * r * 1.4).max(8.0) as usize;
        let mut px = cx + r * start_rad.cos();
        let mut py = cy + r * start_rad.sin();
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let ang = lerp(start_rad, end_rad, t);
            let nx = cx + r * ang.cos();
            let ny = cy + r * ang.sin();
            self.stroke_line(px, py, nx, ny, thick, col);
            px = nx;
            py = ny;
        }
    }

    /// Custom procedural animated Raven mini-avatar:
    /// Sleek obsidian badge with glowing amber orb core, periodic graceful blink/shimmer,
    /// and geometric eye-less raven wing-crest glyph (NOT realistic, NOT blocky).
    fn draw_raven_avatar(&mut self, cx: f32, cy: f32, r: f32, t: f32, thinking: bool, alpha: f32) {
        if alpha <= 0.01 {
            return;
        }
        let pulse = 0.5 + 0.5 * (t * if thinking { 5.0 } else { 2.2 }).sin();
        // Periodic gentle blink/shimmer every ~4.5s
        let blink_phase = t % 4.5;
        let blink = if blink_phase > 4.22 && blink_phase < 4.46 {
            let p = (blink_phase - 4.22) / 0.24;
            1.0 - (p * std::f32::consts::PI).sin() * 0.78
        } else {
            1.0
        };

        // Dark badge disc + hairline ring
        self.fill_circle(cx, cy, r, Rgba::rgba(18, 18, 22, alpha));
        self.stroke_rrect(
            cx - r,
            cy - r,
            r * 2.0,
            r * 2.0,
            r,
            1.0,
            Rgba::rgba(255, 255, 255, 0.14 * alpha),
        );

        // Volumetric amber orb glow inside the badge
        let glow_col = if thinking {
            Rgba::rgba(251, 191, 36, (0.34 + 0.22 * pulse) * alpha)
        } else {
            Rgba::rgba(245, 158, 11, (0.24 + 0.14 * pulse) * alpha)
        };
        self.fill_radial_glow(cx, cy + r * 0.04, r * 0.08, r * 0.96, glow_col);

        // Luminous amber elliptical core (breathes & blinks gracefully)
        let core_rx = r * (0.34 + 0.04 * pulse);
        let core_ry = r * (0.34 + 0.04 * pulse) * blink;
        let x0 = (cx - core_rx - 2.0).floor().max(0.0) as i32;
        let y0 = (cy - core_ry - 2.0).floor().max(0.0) as i32;
        let x1 = (cx + core_rx + 2.0).ceil().min(self.w as f32) as i32;
        let y1 = (cy + core_ry + 2.0).ceil().min(self.h as f32) as i32;
        for py in y0..y1 {
            let ny = (py as f32 + 0.5 - cy) / core_ry.max(0.5);
            for px in x0..x1 {
                let nx = (px as f32 + 0.5 - cx) / core_rx.max(0.5);
                let d = (nx * nx + ny * ny).sqrt() - 1.0;
                let cov = clamp01(0.5 - d * core_ry.min(core_rx));
                if cov > 0.001 {
                    let bright = clamp01(1.0 - (nx * nx + ny * ny).sqrt() * 0.55);
                    let c = Rgba::rgb(245, 158, 11)
                        .lerp(Rgba::rgb(254, 240, 138), bright)
                        .with_alpha(alpha);
                    self.blend_px(px, py, c, cov);
                }
            }
        }

        // Sleek geometric eye-less raven crest / twin wing arcs embracing the orb
        let wing_col = Rgba::rgba(10, 10, 12, 0.92 * alpha);
        let wing_r = r * 0.62;
        let wing_w = (r * 0.14).max(1.4);
        // Upper swept crest arc
        self.stroke_arc(
            cx,
            cy + r * 0.16,
            wing_r,
            std::f32::consts::PI * 1.18,
            std::f32::consts::PI * 1.82,
            wing_w,
            wing_col,
        );
        // Lower folded chevron / beak silhouette
        let b_y = cy + r * 0.34;
        self.stroke_line(
            cx - r * 0.36,
            cy + r * 0.08,
            cx,
            b_y,
            (r * 0.11).max(1.1),
            wing_col,
        );
        self.stroke_line(
            cx + r * 0.36,
            cy + r * 0.08,
            cx,
            b_y,
            (r * 0.11).max(1.1),
            wing_col,
        );

        // Spinning gold halo arc when thinking
        if thinking {
            let start = t * 4.2;
            self.stroke_arc(
                cx,
                cy,
                r - 1.1,
                start,
                start + 1.55,
                1.8,
                Rgba::rgba(252, 211, 77, 0.95 * alpha),
            );
        }
    }

    fn draw_gear(&mut self, cx: f32, cy: f32, r: f32, col: Rgba) {
        let teeth = 8;
        let r_inner = r * 0.66;
        let r_outer = r;
        let w = (r * 0.28).max(1.6);
        for i in 0..teeth {
            let ang = i as f32 * (std::f32::consts::TAU / teeth as f32);
            self.stroke_line(
                cx + ang.cos() * r_inner * 0.85,
                cy + ang.sin() * r_inner * 0.85,
                cx + ang.cos() * r_outer,
                cy + ang.sin() * r_outer,
                w,
                col,
            );
        }
        self.stroke_rrect(cx - r_inner, cy - r_inner, r_inner * 2.0, r_inner * 2.0, r_inner, (r * 0.24).max(1.5), col);
    }

    fn draw_bolt(&mut self, cx: f32, cy: f32, s: f32, col: Rgba) {
        let w = (s * 0.18).max(1.4);
        self.stroke_line(cx + s * 0.16, cy - s * 0.52, cx - s * 0.22, cy + s * 0.04, w, col);
        self.stroke_line(cx - s * 0.22, cy + s * 0.04, cx + s * 0.14, cy + s * 0.04, w, col);
        self.stroke_line(cx + s * 0.14, cy + s * 0.04, cx - s * 0.14, cy + s * 0.54, w, col);
    }

    fn draw_close_x(&mut self, cx: f32, cy: f32, r: f32, col: Rgba) {
        self.stroke_line(cx - r, cy - r, cx + r, cy + r, 1.6, col);
        self.stroke_line(cx + r, cy - r, cx - r, cy + r, 1.6, col);
    }

    /// iOS-style pill toggle switch with smooth animated thumb
    fn draw_toggle(&mut self, x: f32, y: f32, w: f32, h: f32, prog: f32, alpha: f32) {
        let t = clamp01(prog);
        let track = Rgba::rgb(46, 46, 50)
            .lerp(Rgba::rgb(245, 158, 11), t)
            .with_alpha(alpha);
        self.fill_rrect(x, y, w, h, h * 0.5, track);
        if t < 0.99 {
            self.stroke_rrect(
                x,
                y,
                w,
                h,
                h * 0.5,
                1.0,
                Rgba::rgba(255, 255, 255, 0.10 * (1.0 - t) * alpha),
            );
        }
        let pad = 2.5;
        let thumb_r = (h - pad * 2.0) * 0.5;
        let tx = lerp(x + pad + thumb_r, x + w - pad - thumb_r, t);
        let ty = y + h * 0.5;
        self.fill_circle(tx, ty + 0.8, thumb_r, Rgba::rgba(0, 0, 0, 0.28 * alpha));
        self.fill_circle(tx, ty, thumb_r, Rgba::rgba(255, 255, 255, 0.98 * alpha));
    }

    fn measure_text(&self, text: &str, max_w: i32, font: HFONT, flags: UINT) -> (i32, i32) {
        if text.is_empty() {
            return (0, 0);
        }
        let wtext = wide(text);
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: max_w.max(10),
            bottom: 2000,
        };
        unsafe {
            let old = SelectObject(self.txt_hdc, font);
            DrawTextW(
                self.txt_hdc,
                wtext.as_ptr(),
                (wtext.len() - 1) as i32,
                &mut rc,
                flags | DT_CALCRECT | DT_NOPREFIX,
            );
            SelectObject(self.txt_hdc, old);
        }
        ((rc.right - rc.left).max(0), (rc.bottom - rc.top).max(0))
    }

    fn draw_text(
        &mut self,
        text: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        font: HFONT,
        col: Rgba,
        flags: UINT,
    ) {
        if text.is_empty() || w <= 0 || h <= 0 || col.a <= 0.005 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.w);
        let y1 = (y + h).min(self.h);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        // Clear only the target band of the scratch buffer
        unsafe {
            for row in y0..y1 {
                let row_ptr = self.txt_bits.add((row * self.w + x0) as usize);
                ptr::write_bytes(row_ptr, 0, (x1 - x0) as usize);
            }
            let old = SelectObject(self.txt_hdc, font);
            let mut rc = RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            };
            let wtext = wide(text);
            DrawTextW(
                self.txt_hdc,
                wtext.as_ptr(),
                (wtext.len() - 1) as i32,
                &mut rc,
                flags | DT_NOPREFIX,
            );
            GdiFlush();
            SelectObject(self.txt_hdc, old);

            // Composite grayscale coverage from scratch buffer onto ARGB canvas
            for py in y0..y1 {
                let row_off = (py * self.w) as usize;
                for px in x0..x1 {
                    let s = *self.txt_bits.add(row_off + px as usize);
                    let lum = (s & 0xFF).max((s >> 8) & 0xFF).max((s >> 16) & 0xFF);
                    if lum > 0 {
                        let cov = lum as f32 / 255.0;
                        self.blend_px(px, py, col, cov);
                    }
                }
            }
        }
    }

    unsafe fn present(&self, hwnd: HWND, dst_x: i32, dst_y: i32) {
        let pt_dst = POINT { x: dst_x, y: dst_y };
        let sz = SIZE {
            cx: self.w,
            cy: self.h,
        };
        let pt_src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA,
        };
        UpdateLayeredWindow(
            hwnd,
            ptr::null_mut(),
            &pt_dst,
            &sz,
            self.hdc,
            &pt_src,
            0,
            &blend,
            ULW_ALPHA,
        );
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.hdc, self.old_bmp);
            DeleteObject(self.bmp);
            DeleteDC(self.hdc);
            SelectObject(self.txt_hdc, self.txt_old_bmp);
            DeleteObject(self.txt_bmp);
            DeleteDC(self.txt_hdc);
        }
    }
}

// ---------------------------------------------------------------------------
// Text Input Helper (Unicode typing, caret, blink, Ctrl+A/C/V, arrows)
// ---------------------------------------------------------------------------

#[derive(Clone, Default)]
struct TextInput {
    text: String,
    cursor: usize, // char index
    masked: bool,
    scroll_px: f32,
}

impl TextInput {
    fn new(text: String, masked: bool) -> Self {
        let cursor = text.chars().count();
        Self {
            text,
            cursor,
            masked,
            scroll_px: 0.0,
        }
    }

    fn display_text(&self) -> String {
        if self.masked {
            "•".repeat(self.text.chars().count())
        } else {
            self.text.clone()
        }
    }

    fn insert_char(&mut self, ch: char) {
        if ch.is_control() {
            return;
        }
        let byte_idx = self.char_to_byte(self.cursor);
        self.text.insert(byte_idx, ch);
        self.cursor += 1;
    }

    fn insert_str(&mut self, s: &str) {
        for ch in s.chars() {
            self.insert_char(ch);
        }
    }

    fn backspace(&mut self) {
        if self.cursor > 0 {
            let start = self.char_to_byte(self.cursor - 1);
            let end = self.char_to_byte(self.cursor);
            self.text.replace_range(start..end, "");
            self.cursor -= 1;
        }
    }

    fn delete(&mut self) {
        let len = self.text.chars().count();
        if self.cursor < len {
            let start = self.char_to_byte(self.cursor);
            let end = self.char_to_byte(self.cursor + 1);
            self.text.replace_range(start..end, "");
        }
    }

    fn move_left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    fn move_right(&mut self) {
        let len = self.text.chars().count();
        if self.cursor < len {
            self.cursor += 1;
        }
    }

    fn home(&mut self) {
        self.cursor = 0;
    }

    fn end(&mut self) {
        self.cursor = self.text.chars().count();
    }

    fn char_to_byte(&self, ci: usize) -> usize {
        self.text
            .char_indices()
            .nth(ci)
            .map(|(i, _)| i)
            .unwrap_or(self.text.len())
    }

    fn prefix_display(&self) -> String {
        let disp = self.display_text();
        disp.chars().take(self.cursor).collect()
    }
}

// ---------------------------------------------------------------------------
// Spring Animator
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Spring {
    val: f32,
    vel: f32,
    target: f32,
}

impl Spring {
    const fn new(v: f32) -> Self {
        Self {
            val: v,
            vel: 0.0,
            target: v,
        }
    }

    fn step(&mut self, dt: f32, stiffness: f32, damping: f32) {
        let f = -stiffness * (self.val - self.target) - damping * self.vel;
        self.vel += f * dt;
        self.val += self.vel * dt;
        if (self.val - self.target).abs() < 0.05 && self.vel.abs() < 0.1 {
            self.val = self.target;
            self.vel = 0.0;
        }
    }
}

#[derive(Clone, Copy, Default)]
struct HitRect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl HitRect {
    fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

// ---------------------------------------------------------------------------
// Global Thread-Safe Bridge
// ---------------------------------------------------------------------------

static STATUS_BUF: OnceLock<Mutex<String>> = OnceLock::new();
static RESULT_BUF: OnceLock<Mutex<String>> = OnceLock::new();
static MAIN_HWND: OnceLock<Mutex<usize>> = OnceLock::new();

pub fn set_status(msg: &str) {
    let lock = STATUS_BUF.get_or_init(|| Mutex::new(String::new()));
    if let Ok(mut g) = lock.lock() {
        *g = msg.to_string();
    }
    if let Some(m) = MAIN_HWND.get() {
        if let Ok(g) = m.lock() {
            let hwnd = *g as HWND;
            if !hwnd.is_null() {
                unsafe {
                    PostMessageW(hwnd, WM_APP_STATUS, 0, 0);
                }
            }
        }
    }
}

fn post_result(msg: String) {
    let lock = RESULT_BUF.get_or_init(|| Mutex::new(String::new()));
    if let Ok(mut g) = lock.lock() {
        *g = msg;
    }
    if let Some(m) = MAIN_HWND.get() {
        if let Ok(g) = m.lock() {
            let hwnd = *g as HWND;
            if !hwnd.is_null() {
                unsafe {
                    PostMessageW(hwnd, WM_APP_RESULT, 0, 0);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Application State
// ---------------------------------------------------------------------------

const ISLAND_CANVAS_W: i32 = 472;
const ISLAND_CANVAS_H: i32 = 296;
const NOTCH_IDLE_W: f32 = 148.0;
const NOTCH_IDLE_H: f32 = 34.0;
const NOTCH_EXP_W: f32 = 416.0;

const SETTINGS_W: i32 = 420;
const SETTINGS_H: i32 = 472;

const THOUGHT_W: i32 = 380;
const THOUGHT_H: i32 = 104;

struct IslandState {
    hwnd: HWND,
    canvas: Canvas,
    fonts: FontSet,
    screen_w: i32,
    expanded: bool,
    thinking: bool,
    status_text: String,
    subtitle: String,
    input: TextInput,
    start_time: Instant,
    last_frame: Instant,
    caret_t0: Instant,

    // Springs for smooth Dynamic Island morph
    w_spring: Spring,
    h_spring: Spring,
    r_spring: Spring,
    ear_spring: Spring,
    open_alpha: Spring,

    // Cached hit-test rects in canvas coords
    hit_notch: HitRect,
    hit_gear: HitRect,
    hit_bolt: HitRect,
    hit_input: HitRect,
    hit_send: HitRect,
    hover_gear: bool,
    hover_bolt: bool,
    hover_send: bool,

    // Tray icon tracking
    nid_added: bool,
    hotkey_held: bool,
    settings: Settings,

    // Settings window
    settings_hwnd: HWND,
    settings_canvas: Canvas,
    settings_draft: Settings,
    s_fg_key: TextInput,
    s_bk_key: TextInput,
    s_model: TextInput,
    s_focus: usize, // 0=fg, 1=bk, 2=model
    s_voice_prog: Spring,
    s_thoughts_prog: Spring,
    s_confirm_prog: Spring,
    s_hit_close: HitRect,
    s_hit_fg: HitRect,
    s_hit_bk: HitRect,
    s_hit_model: HitRect,
    s_hit_voice: HitRect,
    s_hit_thoughts: HitRect,
    s_hit_confirm: HitRect,
    s_hit_save: HitRect,
    s_hit_kill: HitRect,
    s_hover_close: bool,
    s_hover_save: bool,
    s_hover_kill: bool,
    s_dragging: bool,
    s_drag_dx: i32,
    s_drag_dy: i32,

    // Thought overlay HUD
    thought_hwnd: HWND,
    thought_canvas: Canvas,
    thought_text: String,
    thought_alpha: Spring,
    thought_hide_at: Option<Instant>,
}

static mut APP_STATE: *mut IslandState = ptr::null_mut();

impl IslandState {
    fn elapsed_s(&self) -> f32 {
        self.start_time.elapsed().as_secs_f32()
    }

    fn desired_expanded_h(&self) -> f32 {
        let (_, text_h) = self
            .canvas
            .measure_text(&self.status_text, (NOTCH_EXP_W - 40.0) as i32, self.fonts.body, DT_WORDBREAK);
        let body_h = (text_h as f32).clamp(24.0, 128.0);
        // Header (52) + divider (10) + body + pad (16) + input bar (48) + bottom pad (14)
        (52.0 + 10.0 + body_h + 16.0 + 48.0 + 14.0).clamp(158.0, 272.0)
    }

    fn set_expanded(&mut self, open: bool) {
        self.expanded = open;
        if open {
            self.w_spring.target = NOTCH_EXP_W;
            self.h_spring.target = self.desired_expanded_h();
            self.r_spring.target = 26.0;
            self.ear_spring.target = 13.0;
            self.open_alpha.target = 1.0;
            self.caret_t0 = Instant::now();
            unsafe {
                SetForegroundWindow(self.hwnd);
            }
        } else {
            self.w_spring.target = NOTCH_IDLE_W;
            self.h_spring.target = NOTCH_IDLE_H;
            self.r_spring.target = 17.0;
            self.ear_spring.target = 9.0;
            self.open_alpha.target = 0.0;
            self.hover_gear = false;
            self.hover_bolt = false;
            self.hover_send = false;
        }
    }

    fn submit_prompt(&mut self) {
        let text = self.input.text.trim().to_string();
        if text.is_empty() {
            return;
        }
        self.input = TextInput::new(String::new(), false);
        self.thinking = true;
        self.subtitle = "Thinking…".to_string();
        self.status_text = format!("Working on “{}”…", text);
        self.h_spring.target = self.desired_expanded_h();
        thoughts::push(&format!("→ {}", text));
        self.show_thought(&format!("Thinking: {}", text));

        let settings = self.settings.clone();
        thread::spawn(move || {
            let msg = match brain::handle(&settings, &text, false) {
                Outcome::Reply(r) => r,
                Outcome::Confirm(c) => format!("Needs confirmation first: {}", c),
                Outcome::Desktop(_, r) => r,
                Outcome::Background(t) => format!("Background task started: {}", t),
            };
            post_result(msg);
        });
    }

    fn trigger_bolt(&mut self) {
        self.subtitle = "Quick check".to_string();
        self.thinking = true;
        self.status_text = "Reading checkpoint…".to_string();
        self.h_spring.target = self.desired_expanded_h();
        thread::spawn(|| {
            let cp = brain::read_checkpoint("latest");
            post_result(cp);
        });
    }

    fn show_thought(&mut self, text: &str) {
        if !self.settings.thoughts {
            return;
        }
        self.thought_text = text.to_string();
        self.thought_alpha.target = 1.0;
        self.thought_hide_at = Some(Instant::now() + std::time::Duration::from_millis(3200));
        unsafe {
            if IsWindowVisible(self.thought_hwnd) == 0 {
                ShowWindow(self.thought_hwnd, SW_SHOWNA);
            }
        }
    }

    fn open_settings(&mut self) {
        self.settings = brain::load_settings();
        self.settings_draft = self.settings.clone();
        self.s_fg_key = TextInput::new(self.settings_draft.foreground_key.clone(), true);
        self.s_bk_key = TextInput::new(self.settings_draft.backup_key.clone(), true);
        self.s_model = TextInput::new(self.settings_draft.live_model.clone(), false);
        self.s_focus = 0;
        self.s_voice_prog = Spring::new(if self.settings_draft.voice { 1.0 } else { 0.0 });
        self.s_thoughts_prog = Spring::new(if self.settings_draft.thoughts { 1.0 } else { 0.0 });
        self.s_confirm_prog = Spring::new(if self.settings_draft.confirm_risky { 1.0 } else { 0.0 });
        self.caret_t0 = Instant::now();
        self.render_settings();
        unsafe {
            let sx = (self.screen_w - SETTINGS_W) / 2;
            let sy = 92;
            SetWindowPos(
                self.settings_hwnd,
                HWND_TOPMOST,
                sx,
                sy,
                SETTINGS_W,
                SETTINGS_H,
                SWP_SHOWWINDOW,
            );
            SetForegroundWindow(self.settings_hwnd);
        }
    }

    fn save_settings_and_close(&mut self) {
        self.settings_draft.foreground_key = self.s_fg_key.text.trim().to_string();
        self.settings_draft.backup_key = self.s_bk_key.text.trim().to_string();
        self.settings_draft.live_model = self.s_model.text.trim().to_string();
        self.settings = self.settings_draft.clone();
        let _ = brain::save_settings(&self.settings);
        self.subtitle = "Saved".to_string();
        self.status_text = "Settings updated.".to_string();
        unsafe {
            ShowWindow(self.settings_hwnd, SW_HIDE);
        }
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.001, 0.05);
        self.last_frame = now;

        // Smooth Dynamic Island spring physics (Apple-like micro-overshoot settle)
        self.w_spring.step(dt, 310.0, 27.0);
        self.h_spring.step(dt, 310.0, 27.0);
        self.r_spring.step(dt, 280.0, 26.0);
        self.ear_spring.step(dt, 280.0, 26.0);
        self.open_alpha.step(dt, 340.0, 32.0);

        // Settings toggle spring animations
        self.s_voice_prog.step(dt, 380.0, 30.0);
        self.s_thoughts_prog.step(dt, 380.0, 30.0);
        self.s_confirm_prog.step(dt, 380.0, 30.0);

        // Thought overlay auto-fade
        if let Some(hide_at) = self.thought_hide_at {
            if now >= hide_at {
                self.thought_alpha.target = 0.0;
                self.thought_hide_at = None;
            }
        }
        self.thought_alpha.step(dt, 180.0, 24.0);

        // Poll Ctrl+Alt+Space hold state for push-to-activate feel
        unsafe {
            let ctrl = (GetAsyncKeyState(VK_CONTROL) as u16 & 0x8000) != 0;
            let alt = (GetAsyncKeyState(VK_MENU) as u16 & 0x8000) != 0;
            let spc = (GetAsyncKeyState(VK_SPACE) as u16 & 0x8000) != 0;
            let held = ctrl && alt && spc;
            if held && !self.hotkey_held {
                self.hotkey_held = true;
                self.set_expanded(true);
            } else if !held && self.hotkey_held {
                self.hotkey_held = false;
            }
        }

        self.render_island();

        unsafe {
            if IsWindowVisible(self.settings_hwnd) != 0 {
                self.render_settings();
            }
            if IsWindowVisible(self.thought_hwnd) != 0 {
                if self.thought_alpha.val < 0.01 && self.thought_alpha.target == 0.0 {
                    ShowWindow(self.thought_hwnd, SW_HIDE);
                } else {
                    self.render_thought();
                }
            }
        }
    }

    fn render_island(&mut self) {
        let t = self.elapsed_s();
        let w = self.w_spring.val.clamp(NOTCH_IDLE_W - 8.0, ISLAND_CANVAS_W as f32 - 30.0);
        let h = self.h_spring.val.clamp(NOTCH_IDLE_H - 4.0, ISLAND_CANVAS_H as f32 - 6.0);
        let r_bot = self.r_spring.val.clamp(8.0, 32.0);
        let ear_r = self.ear_spring.val.clamp(0.0, 16.0);
        let open_a = clamp01(self.open_alpha.val);
        let idle_a = clamp01(1.0 - open_a * 2.2);
        let exp_a = smoothstep(0.18, 0.92, open_a);

        let nx = (ISLAND_CANVAS_W as f32 - w) * 0.5;
        self.hit_notch = HitRect { x: nx, y: 0.0, w, h };

        self.canvas.clear();

        // Flush-top pure black Dynamic Island / camera notch shape
        self.canvas.fill_notch(
            nx,
            w,
            h,
            r_bot,
            ear_r,
            Rgba::rgb(0, 0, 0),
            Rgba::rgba(255, 255, 255, 0.14),
        );

        // Subtle inner amber glow at top-center while thinking
        if self.thinking {
            let glow = 0.08 + 0.06 * (t * 4.0).sin();
            self.canvas.fill_radial_glow(
                nx + w * 0.5,
                6.0,
                2.0,
                w * 0.38,
                Rgba::rgba(245, 158, 11, glow),
            );
        }

        // ---------------- Idle Notch Content ----------------
        if idle_a > 0.02 {
            let av_r = 10.0;
            let av_cx = nx + 24.0;
            let av_cy = h * 0.5;
            self.canvas
                .draw_raven_avatar(av_cx, av_cy, av_r, t, self.thinking, idle_a);

            self.canvas.draw_text(
                "Raven",
                (av_cx + av_r + 9.0) as i32,
                0,
                (w - 54.0) as i32,
                h as i32,
                self.fonts.notch,
                Rgba::rgba(248, 248, 250, 0.96 * idle_a),
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );

            // Subtle live amber dot right side of idle notch
            let dot_a = if self.thinking {
                0.55 + 0.45 * (t * 6.0).sin()
            } else {
                0.35 + 0.20 * (t * 2.0).sin()
            };
            self.canvas.fill_circle(
                nx + w - 18.0,
                h * 0.5,
                3.0,
                Rgba::rgba(245, 158, 11, dot_a * idle_a),
            );
        }

        // ---------------- Expanded Dynamic Island ----------------
        if exp_a > 0.02 {
            let pad_x = 18.0;
            let inner_w = w - pad_x * 2.0;

            // Header: Avatar left, Title + status beside it, Bolt + Gear top-right
            let av_r = 15.0;
            let av_cx = nx + pad_x + av_r;
            let av_cy = 27.0;
            self.canvas
                .draw_raven_avatar(av_cx, av_cy, av_r, t, self.thinking, exp_a);

            let tx = (av_cx + av_r + 11.0) as i32;
            self.canvas.draw_text(
                "Raven",
                tx,
                11,
                180,
                18,
                self.fonts.title,
                Rgba::rgba(255, 255, 255, 0.98 * exp_a),
                DT_LEFT | DT_SINGLELINE,
            );
            let sub_col = if self.thinking {
                Rgba::rgba(251, 191, 36, 0.92 * exp_a)
            } else {
                Rgba::rgba(161, 161, 170, 0.90 * exp_a)
            };
            self.canvas.draw_text(
                &self.subtitle,
                tx,
                29,
                180,
                14,
                self.fonts.small,
                sub_col,
                DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS,
            );

            // Top-right Gear button
            let gear_cx = nx + w - pad_x - 13.0;
            let gear_cy = 27.0;
            self.hit_gear = HitRect {
                x: gear_cx - 14.0,
                y: gear_cy - 14.0,
                w: 28.0,
                h: 28.0,
            };
            if self.hover_gear {
                self.canvas.fill_circle(
                    gear_cx,
                    gear_cy,
                    13.0,
                    Rgba::rgba(255, 255, 255, 0.12 * exp_a),
                );
            }
            self.canvas.draw_gear(
                gear_cx,
                gear_cy,
                7.2,
                Rgba::rgba(228, 228, 231, (if self.hover_gear { 1.0 } else { 0.78 }) * exp_a),
            );

            // Top-right Bolt quick-action button
            let bolt_cx = gear_cx - 32.0;
            let bolt_cy = 27.0;
            self.hit_bolt = HitRect {
                x: bolt_cx - 14.0,
                y: bolt_cy - 14.0,
                w: 28.0,
                h: 28.0,
            };
            if self.hover_bolt {
                self.canvas.fill_circle(
                    bolt_cx,
                    bolt_cy,
                    13.0,
                    Rgba::rgba(245, 158, 11, 0.18 * exp_a),
                );
            }
            self.canvas.draw_bolt(
                bolt_cx,
                bolt_cy,
                12.5,
                Rgba::rgba(251, 191, 36, (if self.hover_bolt { 1.0 } else { 0.80 }) * exp_a),
            );

            // Subtle hairline divider
            self.canvas.fill_rrect(
                nx + pad_x,
                51.0,
                inner_w,
                1.0,
                0.5,
                Rgba::rgba(255, 255, 255, 0.08 * exp_a),
            );

            // Wrapped status / response text area with clean padding & line spacing
            let body_top = 62.0;
            let input_h = 38.0;
            let input_y = h - 14.0 - input_h;
            let body_h = (input_y - body_top - 10.0).max(20.0);
            self.canvas.draw_text(
                &self.status_text,
                (nx + pad_x) as i32,
                body_top as i32,
                inner_w as i32,
                body_h as i32,
                self.fonts.body,
                Rgba::rgba(228, 228, 231, 0.94 * exp_a),
                DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS,
            );

            // Input bar + White Send Pill
            let send_w = 66.0;
            let gap = 8.0;
            let field_w = inner_w - send_w - gap;
            let field_x = nx + pad_x;
            self.hit_input = HitRect {
                x: field_x,
                y: input_y,
                w: field_w,
                h: input_h,
            };

            self.canvas.fill_rrect(
                field_x,
                input_y,
                field_w,
                input_h,
                19.0,
                Rgba::rgba(20, 20, 23, 0.98 * exp_a),
            );
            self.canvas.stroke_rrect(
                field_x,
                input_y,
                field_w,
                input_h,
                19.0,
                1.0,
                Rgba::rgba(245, 158, 11, 0.42 * exp_a),
            );

            let text_x = (field_x + 15.0) as i32;
            let text_max_w = (field_w - 28.0) as i32;
            if self.input.text.is_empty() {
                self.canvas.draw_text(
                    "Ask Raven anything…",
                    text_x,
                    input_y as i32,
                    text_max_w,
                    input_h as i32,
                    self.fonts.body,
                    Rgba::rgba(113, 113, 122, 0.90 * exp_a),
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
            } else {
                self.canvas.draw_text(
                    &self.input.text,
                    text_x,
                    input_y as i32,
                    text_max_w,
                    input_h as i32,
                    self.fonts.body,
                    Rgba::rgba(255, 255, 255, 0.98 * exp_a),
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
            }

            // Always-blinking smooth caret
            let blink_on = ((self.caret_t0.elapsed().as_secs_f32() * 1.9).fract()) < 0.58;
            if blink_on && self.expanded {
                let prefix = self.input.prefix_display();
                let (pw, _) = self.canvas.measure_text(&prefix, 2000, self.fonts.body, DT_SINGLELINE);
                let cx = (text_x + pw.min(text_max_w - 2)) as f32;
                self.canvas.fill_rrect(
                    cx,
                    input_y + 10.0,
                    1.8,
                    input_h - 20.0,
                    0.9,
                    Rgba::rgba(251, 191, 36, 0.98 * exp_a),
                );
            }

            // White Send pill button
            let send_x = field_x + field_w + gap;
            self.hit_send = HitRect {
                x: send_x,
                y: input_y,
                w: send_w,
                h: input_h,
            };
            let send_bg = if self.hover_send {
                Rgba::rgba(244, 244, 245, exp_a)
            } else {
                Rgba::rgba(255, 255, 255, exp_a)
            };
            self.canvas.fill_rrect(send_x, input_y, send_w, input_h, 19.0, send_bg);
            self.canvas.draw_text(
                "Send",
                send_x as i32,
                input_y as i32,
                send_w as i32,
                input_h as i32,
                self.fonts.button,
                Rgba::rgba(10, 10, 12, exp_a),
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        } else {
            self.hit_gear = HitRect::default();
            self.hit_bolt = HitRect::default();
            self.hit_input = HitRect::default();
            self.hit_send = HitRect::default();
        }

        let dst_x = (self.screen_w - ISLAND_CANVAS_W) / 2;
        unsafe {
            self.canvas.present(self.hwnd, dst_x, 0);
        }
    }

    fn render_settings(&mut self) {
        let t = self.elapsed_s();
        let w = SETTINGS_W as f32;
        let h = SETTINGS_H as f32;
        let pad = 24.0;
        let inner_w = w - pad * 2.0;

        self.settings_canvas.clear();

        // Black glass card with smooth rounded corners & subtle hairline border
        self.settings_canvas
            .fill_rrect(1.0, 1.0, w - 2.0, h - 2.0, 24.0, Rgba::rgba(10, 10, 12, 0.97));
        self.settings_canvas.stroke_rrect(
            1.0,
            1.0,
            w - 2.0,
            h - 2.0,
            24.0,
            1.0,
            Rgba::rgba(255, 255, 255, 0.13),
        );

        // Header with animated Raven avatar
        self.settings_canvas
            .draw_raven_avatar(pad + 18.0, 38.0, 16.0, t, false, 1.0);
        self.settings_canvas.draw_text(
            "Raven Settings",
            (pad + 46.0) as i32,
            21,
            220,
            20,
            self.fonts.title,
            Rgba::rgb(255, 255, 255),
            DT_LEFT | DT_SINGLELINE,
        );
        self.settings_canvas.draw_text(
            "Preferences & Model",
            (pad + 46.0) as i32,
            40,
            220,
            15,
            self.fonts.small,
            Rgba::rgb(161, 161, 170),
            DT_LEFT | DT_SINGLELINE,
        );

        // Custom Close X button
        let ccx = w - pad - 12.0;
        let ccy = 38.0;
        self.s_hit_close = HitRect {
            x: ccx - 14.0,
            y: ccy - 14.0,
            w: 28.0,
            h: 28.0,
        };
        if self.s_hover_close {
            self.settings_canvas
                .fill_circle(ccx, ccy, 13.0, Rgba::rgba(255, 255, 255, 0.12));
        }
        self.settings_canvas.draw_close_x(
            ccx,
            ccy,
            5.0,
            Rgba::rgba(212, 212, 216, if self.s_hover_close { 1.0 } else { 0.78 }),
        );

        // Divider
        self.settings_canvas
            .fill_rrect(pad, 70.0, inner_w, 1.0, 0.5, Rgba::rgba(255, 255, 255, 0.08));

        // Labelled dark input fields with amber focus ring
        let draw_field = |canvas: &mut Canvas,
                          fonts: &FontSet,
                          label: &str,
                          inp: &TextInput,
                          y: f32,
                          focused: bool,
                          caret_on: bool|
         -> HitRect {
            canvas.draw_text(
                label,
                pad as i32,
                y as i32,
                inner_w as i32,
                16,
                fonts.micro,
                if focused {
                    Rgba::rgb(251, 191, 36)
                } else {
                    Rgba::rgb(161, 161, 170)
                },
                DT_LEFT | DT_SINGLELINE,
            );
            let fy = y + 18.0;
            let fh = 36.0;
            canvas.fill_rrect(pad, fy, inner_w, fh, 12.0, Rgba::rgb(20, 20, 24));
            let ring_col = if focused {
                Rgba::rgba(245, 158, 11, 0.78)
            } else {
                Rgba::rgba(255, 255, 255, 0.10)
            };
            canvas.stroke_rrect(pad, fy, inner_w, fh, 12.0, if focused { 1.4 } else { 1.0 }, ring_col);
            let disp = inp.display_text();
            let tx = (pad + 12.0) as i32;
            let tw = (inner_w - 24.0) as i32;
            canvas.draw_text(
                &disp,
                tx,
                fy as i32,
                tw,
                fh as i32,
                fonts.body,
                Rgba::rgb(248, 248, 250),
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            if focused && caret_on {
                let pref = inp.prefix_display();
                let (pw, _) = canvas.measure_text(&pref, 2000, fonts.body, DT_SINGLELINE);
                let cx = (tx + pw.min(tw - 2)) as f32;
                canvas.fill_rrect(cx, fy + 9.0, 1.6, fh - 18.0, 0.8, Rgba::rgb(251, 191, 36));
            }
            HitRect {
                x: pad,
                y: fy,
                w: inner_w,
                h: fh,
            }
        };

        let caret_on = ((self.caret_t0.elapsed().as_secs_f32() * 1.9).fract()) < 0.58;
        self.s_hit_fg = draw_field(
            &mut self.settings_canvas,
            &self.fonts,
            "FOREGROUND API KEY",
            &self.s_fg_key,
            84.0,
            self.s_focus == 0,
            caret_on,
        );
        self.s_hit_bk = draw_field(
            &mut self.settings_canvas,
            &self.fonts,
            "BACKUP API KEY",
            &self.s_bk_key,
            150.0,
            self.s_focus == 1,
            caret_on,
        );
        self.s_hit_model = draw_field(
            &mut self.settings_canvas,
            &self.fonts,
            "LIVE MODEL",
            &self.s_model,
            216.0,
            self.s_focus == 2,
            caret_on,
        );

        // Divider above toggles
        self.settings_canvas
            .fill_rrect(pad, 282.0, inner_w, 1.0, 0.5, Rgba::rgba(255, 255, 255, 0.08));

        // iOS-style pill toggle switches
        let draw_toggle_row = |canvas: &mut Canvas, fonts: &FontSet, title: &str, desc: &str, y: f32, prog: f32| -> HitRect {
            canvas.draw_text(
                title,
                pad as i32,
                y as i32,
                250,
                18,
                fonts.body,
                Rgba::rgb(244, 244, 245),
                DT_LEFT | DT_SINGLELINE,
            );
            canvas.draw_text(
                desc,
                pad as i32,
                (y + 17.0) as i32,
                260,
                14,
                fonts.small,
                Rgba::rgb(113, 113, 122),
                DT_LEFT | DT_SINGLELINE,
            );
            let tw = 44.0;
            let th = 24.0;
            let tx = w - pad - tw;
            let ty = y + 3.0;
            canvas.draw_toggle(tx, ty, tw, th, prog, 1.0);
            HitRect {
                x: pad,
                y: y - 4.0,
                w: inner_w,
                h: 38.0,
            }
        };

        self.s_hit_voice = draw_toggle_row(
            &mut self.settings_canvas,
            &self.fonts,
            "Voice Output",
            "Speak responses silently in background",
            296.0,
            self.s_voice_prog.val,
        );
        self.s_hit_thoughts = draw_toggle_row(
            &mut self.settings_canvas,
            &self.fonts,
            "Thought Overlay",
            "Show fading HUD while processing",
            340.0,
            self.s_thoughts_prog.val,
        );
        self.s_hit_confirm = draw_toggle_row(
            &mut self.settings_canvas,
            &self.fonts,
            "Confirm Risky Actions",
            "Prompt before destructive commands",
            384.0,
            self.s_confirm_prog.val,
        );

        // Footer custom pills: Kill (dark red) + Save (crisp white)
        let btn_y = h - 54.0;
        let btn_h = 36.0;
        let kill_w = 104.0;
        let save_w = inner_w - kill_w - 10.0;

        self.s_hit_kill = HitRect {
            x: pad,
            y: btn_y,
            w: kill_w,
            h: btn_h,
        };
        let kill_bg = if self.s_hover_kill {
            Rgba::rgb(64, 20, 26)
        } else {
            Rgba::rgb(38, 16, 20)
        };
        self.settings_canvas
            .fill_rrect(pad, btn_y, kill_w, btn_h, 18.0, kill_bg);
        self.settings_canvas
            .stroke_rrect(pad, btn_y, kill_w, btn_h, 18.0, 1.0, Rgba::rgba(255, 69, 58, 0.38));
        self.settings_canvas.draw_text(
            "Kill",
            pad as i32,
            btn_y as i32,
            kill_w as i32,
            btn_h as i32,
            self.fonts.button,
            Rgba::rgb(255, 92, 82),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        let save_x = pad + kill_w + 10.0;
        self.s_hit_save = HitRect {
            x: save_x,
            y: btn_y,
            w: save_w,
            h: btn_h,
        };
        let save_bg = if self.s_hover_save {
            Rgba::rgb(238, 238, 240)
        } else {
            Rgba::rgb(255, 255, 255)
        };
        self.settings_canvas
            .fill_rrect(save_x, btn_y, save_w, btn_h, 18.0, save_bg);
        self.settings_canvas.draw_text(
            "Save Changes",
            save_x as i32,
            btn_y as i32,
            save_w as i32,
            btn_h as i32,
            self.fonts.button,
            Rgba::rgb(10, 10, 12),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        unsafe {
            let mut rc = RECT::default();
            GetWindowRect(self.settings_hwnd, &mut rc);
            self.settings_canvas
                .present(self.settings_hwnd, rc.left, rc.top);
        }
    }

    fn render_thought(&mut self) {
        let a = clamp01(self.thought_alpha.val);
        if a <= 0.01 {
            return;
        }
        self.thought_canvas.clear();
        let (tw, th) = self
            .thought_canvas
            .measure_text(&self.thought_text, THOUGHT_W - 40, self.fonts.small, DT_WORDBREAK);
        let pw = (tw as f32 + 34.0).clamp(140.0, THOUGHT_W as f32 - 8.0);
        let ph = (th as f32 + 20.0).clamp(32.0, THOUGHT_H as f32 - 8.0);
        let px = (THOUGHT_W as f32 - pw) * 0.5;
        let py = 4.0;

        self.thought_canvas
            .fill_rrect(px, py, pw, ph, ph.min(20.0) * 0.5, Rgba::rgba(12, 12, 14, 0.88 * a));
        self.thought_canvas.stroke_rrect(
            px,
            py,
            pw,
            ph,
            ph.min(20.0) * 0.5,
            1.0,
            Rgba::rgba(255, 255, 255, 0.12 * a),
        );
        self.thought_canvas.draw_text(
            &self.thought_text,
            (px + 16.0) as i32,
            (py + 9.0) as i32,
            (pw - 32.0) as i32,
            (ph - 16.0) as i32,
            self.fonts.small,
            Rgba::rgba(228, 228, 231, 0.92 * a),
            DT_CENTER | DT_WORDBREAK,
        );

        let dst_x = (self.screen_w - THOUGHT_W) / 2;
        let dst_y = (self.h_spring.val + 14.0) as i32;
        unsafe {
            self.thought_canvas.present(self.thought_hwnd, dst_x, dst_y);
        }
    }

    fn active_settings_input(&mut self) -> &mut TextInput {
        match self.s_focus {
            0 => &mut self.s_fg_key,
            1 => &mut self.s_bk_key,
            _ => &mut self.s_model,
        }
    }
}

// ---------------------------------------------------------------------------
// Crisp Programmatic Tray Icon (zero .ico files needed)
// ---------------------------------------------------------------------------

unsafe fn create_tray_icon() -> HICON {
    let sz = 32i32;
    let mut c = Canvas::new(sz, sz);
    c.clear();
    c.draw_raven_avatar(16.0, 16.0, 14.0, 0.0, false, 1.0);
    let mut bi: BITMAPINFO = mem::zeroed();
    bi.bmiHeader.biSize = mem::size_of::<BITMAPINFOHEADER>() as DWORD;
    bi.bmiHeader.biWidth = sz;
    bi.bmiHeader.biHeight = -sz;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 1;
    bi.bmiHeader.biCompression = BI_RGB;
    let mut mask_bits: *mut core::ffi::c_void = ptr::null_mut();
    let mask_bmp = CreateDIBSection(
        c.hdc,
        &bi,
        DIB_RGB_COLORS,
        &mut mask_bits,
        ptr::null_mut(),
        0,
    );
    let ii = ICONINFO {
        fIcon: TRUE,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask_bmp,
        hbmColor: c.bmp,
    };
    let icon = CreateIconIndirect(&ii);
    if !mask_bmp.is_null() {
        DeleteObject(mask_bmp);
    }
    icon
}

unsafe fn add_tray_icon(hwnd: HWND, icon: HICON) {
    let mut nid: NOTIFYICONDATAW = mem::zeroed();
    nid.cbSize = mem::size_of::<NOTIFYICONDATAW>() as DWORD;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_APP_TRAY;
    nid.hIcon = icon;
    let tip = wide("Raven");
    for (i, ch) in tip.iter().take(127).enumerate() {
        nid.szTip[i] = *ch;
    }
    Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = mem::zeroed();
    nid.cbSize = mem::size_of::<NOTIFYICONDATAW>() as DWORD;
    nid.hWnd = hwnd;
    nid.uID = 1;
    Shell_NotifyIconW(NIM_DELETE, &nid);
}

unsafe fn show_tray_menu(hwnd: HWND) {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    AppendMenuW(menu, MF_STRING, MENU_ACTIVATE, wide("Activate").as_ptr());
    AppendMenuW(menu, MF_STRING, MENU_SLEEP, wide("Sleep").as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
    AppendMenuW(menu, MF_STRING, MENU_SETTINGS, wide("Settings").as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
    AppendMenuW(menu, MF_STRING, MENU_KILL, wide("Kill").as_ptr());

    let mut pt = POINT::default();
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
        pt.x,
        pt.y,
        0,
        hwnd,
        ptr::null(),
    );
    DestroyMenu(menu);

    let st = APP_STATE;
    if st.is_null() {
        return;
    }
    match cmd as usize {
        MENU_ACTIVATE => (*st).set_expanded(true),
        MENU_SLEEP => (*st).set_expanded(false),
        MENU_SETTINGS => (*st).open_settings(),
        MENU_KILL => { PostMessageW(hwnd, WM_APP_KILL, 0, 0); }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Window Procedures
// ---------------------------------------------------------------------------

unsafe extern "system" fn island_wnd_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let st = APP_STATE;
    if st.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    match msg {
        WM_TIMER => {
            if wparam == TIMER_FRAME {
                (*st).tick();
            } else if wparam == TIMER_THOUGHT {
                if let Some(blk) = thoughts::next_block() {
                    (*st).show_thought(&format!("{:?}", blk));
                }
            }
            0
        }
        WM_HOTKEY => {
            if wparam as i32 == HOTKEY_ID {
                let open = !(*st).expanded;
                (*st).set_expanded(open);
            }
            0
        }
        WM_ACTIVATE => {
            if (wparam & 0xFFFF) == WA_INACTIVE && (*st).expanded {
                (*st).set_expanded(false);
            }
            0
        }
        WM_APP_TRAY => {
            let ev = (lparam & 0xFFFF) as UINT;
            if ev == WM_RBUTTONUP || ev == WM_LBUTTONUP {
                show_tray_menu(hwnd);
            }
            0
        }
        WM_APP_STATUS => {
            if let Some(m) = STATUS_BUF.get() {
                if let Ok(g) = m.lock() {
                    (*st).status_text = g.clone();
                    if (*st).expanded {
                        (*st).h_spring.target = (*st).desired_expanded_h();
                    }
                }
            }
            0
        }
        WM_APP_RESULT => {
            (*st).thinking = false;
            (*st).subtitle = "Ready".to_string();
            if let Some(m) = RESULT_BUF.get() {
                if let Ok(g) = m.lock() {
                    (*st).status_text = g.clone();
                    if (*st).settings.voice {
                        speak_async(&g);
                    }
                }
            }
            if (*st).expanded {
                (*st).h_spring.target = (*st).desired_expanded_h();
            }
            0
        }
        WM_APP_SHOW_SETTINGS => {
            (*st).open_settings();
            0
        }
        WM_APP_KILL => {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
            0
        }
        WM_MOUSEMOVE => {
            let mx = loword(lparam) as f32;
            let my = hiword(lparam) as f32;
            (*st).hover_gear = (*st).hit_gear.contains(mx, my);
            (*st).hover_bolt = (*st).hit_bolt.contains(mx, my);
            (*st).hover_send = (*st).hit_send.contains(mx, my);
            0
        }
        WM_SETCURSOR => {
            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            let mut rc = RECT::default();
            GetWindowRect(hwnd, &mut rc);
            let mx = (pt.x - rc.left) as f32;
            let my = (pt.y - rc.top) as f32;
            let cur = if (*st).expanded && (*st).hit_input.contains(mx, my) {
                IDC_IBEAM
            } else if (*st).hit_gear.contains(mx, my)
                || (*st).hit_bolt.contains(mx, my)
                || (*st).hit_send.contains(mx, my)
                || (!(*st).expanded && (*st).hit_notch.contains(mx, my))
            {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            SetCursor(LoadCursorW(ptr::null_mut(), cur));
            1
        }
        WM_LBUTTONDOWN => {
            let mx = loword(lparam) as f32;
            let my = hiword(lparam) as f32;
            if !(*st).expanded {
                if (*st).hit_notch.contains(mx, my) {
                    (*st).set_expanded(true);
                }
            } else if (*st).hit_gear.contains(mx, my) {
                (*st).open_settings();
            } else if (*st).hit_bolt.contains(mx, my) {
                (*st).trigger_bolt();
            } else if (*st).hit_send.contains(mx, my) {
                (*st).submit_prompt();
            } else if (*st).hit_input.contains(mx, my) {
                (*st).caret_t0 = Instant::now();
            } else if !(*st).hit_notch.contains(mx, my) {
                (*st).set_expanded(false);
            }
            0
        }
        WM_KEYDOWN => {
            let ctrl = (GetKeyState(VK_CONTROL) as u16 & 0x8000) != 0;
            match wparam {
                VK_ESCAPE => (*st).set_expanded(false),
                VK_RETURN => (*st).submit_prompt(),
                VK_BACK => {
                    (*st).input.backspace();
                    (*st).caret_t0 = Instant::now();
                }
                VK_DELETE => {
                    (*st).input.delete();
                    (*st).caret_t0 = Instant::now();
                }
                VK_LEFT => {
                    (*st).input.move_left();
                    (*st).caret_t0 = Instant::now();
                }
                VK_RIGHT => {
                    (*st).input.move_right();
                    (*st).caret_t0 = Instant::now();
                }
                VK_HOME => (*st).input.home(),
                VK_END => (*st).input.end(),
                0x56 if ctrl => {
                    if let Some(txt) = get_clipboard_text() {
                        (*st).input.insert_str(&txt);
                        (*st).caret_t0 = Instant::now();
                    }
                }
                0x43 if ctrl => {
                    set_clipboard_text(&(*st).input.text);
                }
                _ => {}
            }
            0
        }
        WM_CHAR => {
            if (*st).expanded {
                let code = wparam as u32;
                if code >= 32 {
                    if let Some(ch) = char::from_u32(code) {
                        (*st).input.insert_char(ch);
                        (*st).caret_t0 = Instant::now();
                    }
                }
            }
            0
        }
        WM_CLOSE => {
            KillTimer(hwnd, TIMER_FRAME);
            KillTimer(hwnd, TIMER_THOUGHT);
            UnregisterHotKey(hwnd, HOTKEY_ID);
            if (*st).nid_added {
                remove_tray_icon(hwnd);
                (*st).nid_added = false;
            }
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let st = APP_STATE;
    if st.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    match msg {
        WM_MOUSEMOVE => {
            let mx = loword(lparam) as f32;
            let my = hiword(lparam) as f32;
            if (*st).s_dragging {
                let mut pt = POINT::default();
                GetCursorPos(&mut pt);
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    pt.x - (*st).s_drag_dx,
                    pt.y - (*st).s_drag_dy,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER,
                );
            } else {
                (*st).s_hover_close = (*st).s_hit_close.contains(mx, my);
                (*st).s_hover_save = (*st).s_hit_save.contains(mx, my);
                (*st).s_hover_kill = (*st).s_hit_kill.contains(mx, my);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let mx = loword(lparam) as f32;
            let my = hiword(lparam) as f32;
            if (*st).s_hit_close.contains(mx, my) {
                ShowWindow(hwnd, SW_HIDE);
            } else if (*st).s_hit_fg.contains(mx, my) {
                (*st).s_focus = 0;
                (*st).caret_t0 = Instant::now();
            } else if (*st).s_hit_bk.contains(mx, my) {
                (*st).s_focus = 1;
                (*st).caret_t0 = Instant::now();
            } else if (*st).s_hit_model.contains(mx, my) {
                (*st).s_focus = 2;
                (*st).caret_t0 = Instant::now();
            } else if (*st).s_hit_voice.contains(mx, my) {
                (*st).settings_draft.voice = !(*st).settings_draft.voice;
                (*st).s_voice_prog.target = if (*st).settings_draft.voice { 1.0 } else { 0.0 };
            } else if (*st).s_hit_thoughts.contains(mx, my) {
                (*st).settings_draft.thoughts = !(*st).settings_draft.thoughts;
                (*st).s_thoughts_prog.target = if (*st).settings_draft.thoughts { 1.0 } else { 0.0 };
            } else if (*st).s_hit_confirm.contains(mx, my) {
                (*st).settings_draft.confirm_risky = !(*st).settings_draft.confirm_risky;
                (*st).s_confirm_prog.target = if (*st).settings_draft.confirm_risky { 1.0 } else { 0.0 };
            } else if (*st).s_hit_save.contains(mx, my) {
                (*st).save_settings_and_close();
            } else if (*st).s_hit_kill.contains(mx, my) {
                PostMessageW((*st).hwnd, WM_APP_KILL, 0, 0);
            } else if my < 70.0 {
                // Drag settings window by header
                let mut pt = POINT::default();
                GetCursorPos(&mut pt);
                let mut rc = RECT::default();
                GetWindowRect(hwnd, &mut rc);
                (*st).s_drag_dx = pt.x - rc.left;
                (*st).s_drag_dy = pt.y - rc.top;
                (*st).s_dragging = true;
                SetCapture(hwnd);
            }
            0
        }
        WM_LBUTTONUP => {
            if (*st).s_dragging {
                (*st).s_dragging = false;
                ReleaseCapture();
            }
            0
        }
        WM_SETCURSOR => {
            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            let mut rc = RECT::default();
            GetWindowRect(hwnd, &mut rc);
            let mx = (pt.x - rc.left) as f32;
            let my = (pt.y - rc.top) as f32;
            let cur = if (*st).s_hit_fg.contains(mx, my)
                || (*st).s_hit_bk.contains(mx, my)
                || (*st).s_hit_model.contains(mx, my)
            {
                IDC_IBEAM
            } else if (*st).s_hit_close.contains(mx, my)
                || (*st).s_hit_voice.contains(mx, my)
                || (*st).s_hit_thoughts.contains(mx, my)
                || (*st).s_hit_confirm.contains(mx, my)
                || (*st).s_hit_save.contains(mx, my)
                || (*st).s_hit_kill.contains(mx, my)
            {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            SetCursor(LoadCursorW(ptr::null_mut(), cur));
            1
        }
        WM_KEYDOWN => {
            let ctrl = (GetKeyState(VK_CONTROL) as u16 & 0x8000) != 0;
            match wparam {
                VK_ESCAPE => {
                    ShowWindow(hwnd, SW_HIDE);
                }
                VK_TAB => {
                    (*st).s_focus = ((*st).s_focus + 1) % 3;
                    (*st).caret_t0 = Instant::now();
                }
                VK_RETURN => (*st).save_settings_and_close(),
                VK_BACK => {
                    (*st).active_settings_input().backspace();
                    (*st).caret_t0 = Instant::now();
                }
                VK_DELETE => {
                    (*st).active_settings_input().delete();
                    (*st).caret_t0 = Instant::now();
                }
                VK_LEFT => (*st).active_settings_input().move_left(),
                VK_RIGHT => (*st).active_settings_input().move_right(),
                VK_HOME => (*st).active_settings_input().home(),
                VK_END => (*st).active_settings_input().end(),
                0x56 if ctrl => {
                    if let Some(txt) = get_clipboard_text() {
                        (*st).active_settings_input().insert_str(&txt);
                        (*st).caret_t0 = Instant::now();
                    }
                }
                0x43 if ctrl => {
                    let s = (*st).active_settings_input().text.clone();
                    set_clipboard_text(&s);
                }
                _ => {}
            }
            0
        }
        WM_CHAR => {
            let code = wparam as u32;
            if code >= 32 {
                if let Some(ch) = char::from_u32(code) {
                    (*st).active_settings_input().insert_char(ch);
                    (*st).caret_t0 = Instant::now();
                }
            }
            0
        }
        WM_CLOSE => {
            ShowWindow(hwnd, SW_HIDE);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn thought_wnd_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

// ---------------------------------------------------------------------------
// Entry Point
// ---------------------------------------------------------------------------

pub fn run() {
    unsafe {
        SetProcessDPIAware();
        let hinst = GetModuleHandleW(ptr::null());
        let screen_w = GetSystemMetrics(SM_CXSCREEN).max(800);

        let cls_island = wide("RavenIslandClass");
        let cls_settings = wide("RavenSettingsClass");
        let cls_thought = wide("RavenThoughtClass");

        let wc_island = WNDCLASSEXW {
            cbSize: mem::size_of::<WNDCLASSEXW>() as UINT,
            style: 0,
            lpfnWndProc: Some(island_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: ptr::null_mut(),
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: cls_island.as_ptr(),
            hIconSm: ptr::null_mut(),
        };
        RegisterClassExW(&wc_island);

        let wc_settings = WNDCLASSEXW {
            cbSize: mem::size_of::<WNDCLASSEXW>() as UINT,
            style: 0,
            lpfnWndProc: Some(settings_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: ptr::null_mut(),
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: cls_settings.as_ptr(),
            hIconSm: ptr::null_mut(),
        };
        RegisterClassExW(&wc_settings);

        let wc_thought = WNDCLASSEXW {
            cbSize: mem::size_of::<WNDCLASSEXW>() as UINT,
            style: 0,
            lpfnWndProc: Some(thought_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: ptr::null_mut(),
            hCursor: ptr::null_mut(),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: cls_thought.as_ptr(),
            hIconSm: ptr::null_mut(),
        };
        RegisterClassExW(&wc_thought);

        let island_x = (screen_w - ISLAND_CANVAS_W) / 2;
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            cls_island.as_ptr(),
            wide("Raven").as_ptr(),
            WS_POPUP | WS_VISIBLE,
            island_x,
            0,
            ISLAND_CANVAS_W,
            ISLAND_CANVAS_H,
            ptr::null_mut(),
            ptr::null_mut(),
            hinst,
            ptr::null_mut(),
        );

        let settings_hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            cls_settings.as_ptr(),
            wide("Raven Settings").as_ptr(),
            WS_POPUP,
            (screen_w - SETTINGS_W) / 2,
            92,
            SETTINGS_W,
            SETTINGS_H,
            ptr::null_mut(),
            ptr::null_mut(),
            hinst,
            ptr::null_mut(),
        );

        let thought_hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            cls_thought.as_ptr(),
            wide("Raven Thoughts").as_ptr(),
            WS_POPUP,
            (screen_w - THOUGHT_W) / 2,
            52,
            THOUGHT_W,
            THOUGHT_H,
            ptr::null_mut(),
            ptr::null_mut(),
            hinst,
            ptr::null_mut(),
        );

        let settings = brain::load_settings();
        let initial_status = STATUS_BUF
            .get_or_init(|| Mutex::new("Ready — ask anything or press Ctrl+Alt+Space.".to_string()))
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| "Ready.".to_string());

        let state = Box::new(IslandState {
            hwnd,
            canvas: Canvas::new(ISLAND_CANVAS_W, ISLAND_CANVAS_H),
            fonts: FontSet::new(),
            screen_w,
            expanded: false,
            thinking: false,
            status_text: initial_status,
            subtitle: "Ready".to_string(),
            input: TextInput::new(String::new(), false),
            start_time: Instant::now(),
            last_frame: Instant::now(),
            caret_t0: Instant::now(),
            w_spring: Spring::new(NOTCH_IDLE_W),
            h_spring: Spring::new(NOTCH_IDLE_H),
            r_spring: Spring::new(17.0),
            ear_spring: Spring::new(9.0),
            open_alpha: Spring::new(0.0),
            hit_notch: HitRect::default(),
            hit_gear: HitRect::default(),
            hit_bolt: HitRect::default(),
            hit_input: HitRect::default(),
            hit_send: HitRect::default(),
            hover_gear: false,
            hover_bolt: false,
            hover_send: false,
            nid_added: false,
            hotkey_held: false,
            settings_draft: settings.clone(),
            settings,
            settings_hwnd,
            settings_canvas: Canvas::new(SETTINGS_W, SETTINGS_H),
            s_fg_key: TextInput::new(String::new(), true),
            s_bk_key: TextInput::new(String::new(), true),
            s_model: TextInput::new(String::new(), false),
            s_focus: 0,
            s_voice_prog: Spring::new(0.0),
            s_thoughts_prog: Spring::new(0.0),
            s_confirm_prog: Spring::new(0.0),
            s_hit_close: HitRect::default(),
            s_hit_fg: HitRect::default(),
            s_hit_bk: HitRect::default(),
            s_hit_model: HitRect::default(),
            s_hit_voice: HitRect::default(),
            s_hit_thoughts: HitRect::default(),
            s_hit_confirm: HitRect::default(),
            s_hit_save: HitRect::default(),
            s_hit_kill: HitRect::default(),
            s_hover_close: false,
            s_hover_save: false,
            s_hover_kill: false,
            s_dragging: false,
            s_drag_dx: 0,
            s_drag_dy: 0,
            thought_hwnd,
            thought_canvas: Canvas::new(THOUGHT_W, THOUGHT_H),
            thought_text: String::new(),
            thought_alpha: Spring::new(0.0),
            thought_hide_at: None,
        });

        APP_STATE = Box::into_raw(state);

        let hwnd_lock = MAIN_HWND.get_or_init(|| Mutex::new(0));
        if let Ok(mut g) = hwnd_lock.lock() {
            *g = hwnd as usize;
        }

        // System tray icon (programmatic Raven glyph)
        let tray_icon = create_tray_icon();
        add_tray_icon(hwnd, tray_icon);
        (*APP_STATE).nid_added = true;

        // Global hotkey: Ctrl+Alt+Space
        RegisterHotKey(hwnd, HOTKEY_ID, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_SPACE as UINT);

        // Initial flush-top render & timers
        (*APP_STATE).render_island();
        ShowWindow(hwnd, SW_SHOW);
        SetTimer(hwnd, TIMER_FRAME, 16, ptr::null()); // ~60fps spring morph & avatar animation
        SetTimer(hwnd, TIMER_THOUGHT, 3200 as UINT, ptr::null());

        let mut msg: MSG = mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if !tray_icon.is_null() {
            DestroyIcon(tray_icon);
        }
        if !APP_STATE.is_null() {
            let _ = Box::from_raw(APP_STATE);
            APP_STATE = ptr::null_mut();
        }
    }
}
