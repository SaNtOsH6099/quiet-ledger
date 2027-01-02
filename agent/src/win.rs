#![cfg(windows)]
#![allow(
    dead_code,
    non_snake_case,
    non_camel_case_types,
    clippy::too_many_arguments,
    clippy::upper_case_acronyms
)]

use std::cell::RefCell;
use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::Write;
use std::mem::{size_of, zeroed};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command as ProcCommand;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use crate::brain::{self, Outcome, Settings};
use crate::core::Command as RavenCommand;
use crate::thoughts;

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

static STATUS_TEXT: OnceLock<Mutex<String>> = OnceLock::new();
static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static SETTINGS_HWND: AtomicIsize = AtomicIsize::new(0);
static THOUGHT_HWND: AtomicIsize = AtomicIsize::new(0);
static FX_HWND: AtomicIsize = AtomicIsize::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);

pub fn set_status(status: &str) {
    let lock = STATUS_TEXT.get_or_init(|| Mutex::new(String::new()));
    if let Ok(mut g) = lock.lock() {
        g.clear();
        g.push_str(status);
    }
    let hwnd = MAIN_HWND.load(Ordering::Relaxed) as ffi::HWND;
    if !hwnd.is_null() {
        unsafe {
            ffi::PostMessageW(hwnd, WM_APP_STATUS, 0, 0);
        }
    }
}

fn take_shared_status() -> Option<String> {
    let lock = STATUS_TEXT.get()?;
    let g = lock.lock().ok()?;
    if g.is_empty() {
        None
    } else {
        Some(g.clone())
    }
}

pub fn run() {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }

    let settings = brain::load_settings();
    let (screen_w, screen_h) = unsafe {
        (
            ffi::GetSystemMetrics(ffi::SM_CXSCREEN).max(1024),
            ffi::GetSystemMetrics(ffi::SM_CYSCREEN).max(768),
        )
    };

    let h_instance = unsafe { ffi::GetModuleHandleW(null()) };

    // Prevent duplicate instances cleanly.
    let mutex_name = wide("Global\\RavenAgentWinMutex_v2");
    let _guard_mutex = unsafe { ffi::CreateMutexW(null_mut(), 0, mutex_name.as_ptr()) };
    if unsafe { ffi::GetLastError() } == ffi::ERROR_ALREADY_EXISTS {
        RUNNING.store(false, Ordering::SeqCst);
        return;
    }

    // Register window classes.
    register_class(h_instance, CLASS_MAIN, main_wnd_proc);
    register_class(h_instance, CLASS_SETTINGS, settings_wnd_proc);
    register_class(h_instance, CLASS_THOUGHT, thought_wnd_proc);
    register_class(h_instance, CLASS_FX, fx_wnd_proc);

    let init_w = PILL_IDLE_W as i32;
    let init_h = PILL_IDLE_H as i32;
    let init_x = (screen_w - init_w) / 2;

    let main_hwnd = unsafe {
        ffi::CreateWindowExW(
            ffi::WS_EX_LAYERED | ffi::WS_EX_TOPMOST | ffi::WS_EX_TOOLWINDOW,
            wide(CLASS_MAIN).as_ptr(),
            wide("Raven").as_ptr(),
            ffi::WS_POPUP,
            init_x,
            0,
            init_w,
            init_h,
            null_mut(),
            null_mut(),
            h_instance,
            null_mut(),
        )
    };
    if main_hwnd.is_null() {
        RUNNING.store(false, Ordering::SeqCst);
        return;
    }

    let settings_hwnd = unsafe {
        ffi::CreateWindowExW(
            ffi::WS_EX_LAYERED | ffi::WS_EX_TOPMOST | ffi::WS_EX_TOOLWINDOW,
            wide(CLASS_SETTINGS).as_ptr(),
            wide("Raven Settings").as_ptr(),
            ffi::WS_POPUP,
            (screen_w - SETTINGS_W as i32) / 2,
            (PILL_BASE_H as i32 + 120).min((screen_h - SETTINGS_H as i32).max(20)),
            SETTINGS_W as i32,
            SETTINGS_H as i32,
            null_mut(),
            null_mut(),
            h_instance,
            null_mut(),
        )
    };

    let thought_hwnd = unsafe {
        ffi::CreateWindowExW(
            ffi::WS_EX_LAYERED
                | ffi::WS_EX_TOPMOST
                | ffi::WS_EX_TOOLWINDOW
                | ffi::WS_EX_TRANSPARENT
                | ffi::WS_EX_NOACTIVATE,
            wide(CLASS_THOUGHT).as_ptr(),
            wide("Raven Thought").as_ptr(),
            ffi::WS_POPUP,
            (screen_w - THOUGHT_W as i32) / 2,
            PILL_IDLE_H as i32 + 12,
            THOUGHT_W as i32,
            THOUGHT_H as i32,
            null_mut(),
            null_mut(),
            h_instance,
            null_mut(),
        )
    };

    let fx_hwnd = unsafe {
        ffi::CreateWindowExW(
            ffi::WS_EX_LAYERED
                | ffi::WS_EX_TOPMOST
                | ffi::WS_EX_TOOLWINDOW
                | ffi::WS_EX_TRANSPARENT
                | ffi::WS_EX_NOACTIVATE,
            wide(CLASS_FX).as_ptr(),
            wide("Raven FX").as_ptr(),
            ffi::WS_POPUP,
            0,
            0,
            screen_w,
            screen_h,
            null_mut(),
            null_mut(),
            h_instance,
            null_mut(),
        )
    };

    MAIN_HWND.store(main_hwnd as isize, Ordering::SeqCst);
    SETTINGS_HWND.store(settings_hwnd as isize, Ordering::SeqCst);
    THOUGHT_HWND.store(thought_hwnd as isize, Ordering::SeqCst);
    FX_HWND.store(fx_hwnd as isize, Ordering::SeqCst);

    // Create crisp procedural amber orb tray icon.
    let tray_icon = create_amber_orb_icon();
    add_tray_icon(main_hwnd, tray_icon);

    APP.with(|cell| {
        *cell.borrow_mut() = Some(AppState::new(
            main_hwnd,
            settings_hwnd,
            thought_hwnd,
            fx_hwnd,
            tray_icon,
            screen_w,
            screen_h,
            settings,
        ));
    });

    unsafe {
        ffi::ShowWindow(main_hwnd, ffi::SW_SHOWNOACTIVATE);
        ffi::UpdateWindow(main_hwnd);
        ffi::SetTimer(main_hwnd, TIMER_ANIM, 16, None);
    }

    // Initial render.
    APP.with(|cell| {
        if let Some(state) = cell.borrow_mut().as_mut() {
            state.render_main();
        }
    });

    // Standard Win32 message loop.
    let mut msg: ffi::MSG = unsafe { zeroed() };
    loop {
        let ret = unsafe { ffi::GetMessageW(&mut msg, null_mut(), 0, 0) };
        if ret <= 0 {
            break;
        }
        unsafe {
            ffi::TranslateMessage(&msg);
            ffi::DispatchMessageW(&msg);
        }
    }

    // Cleanup.
    unsafe {
        ffi::KillTimer(main_hwnd, TIMER_ANIM);
        remove_tray_icon(main_hwnd);
        if !tray_icon.is_null() {
            ffi::DestroyIcon(tray_icon);
        }
        if !fx_hwnd.is_null() {
            ffi::DestroyWindow(fx_hwnd);
        }
        if !thought_hwnd.is_null() {
            ffi::DestroyWindow(thought_hwnd);
        }
        if !settings_hwnd.is_null() {
            ffi::DestroyWindow(settings_hwnd);
        }
        if !main_hwnd.is_null() {
            ffi::DestroyWindow(main_hwnd);
        }
        if !_guard_mutex.is_null() {
            ffi::CloseHandle(_guard_mutex);
        }
    }

    MAIN_HWND.store(0, Ordering::SeqCst);
    SETTINGS_HWND.store(0, Ordering::SeqCst);
    THOUGHT_HWND.store(0, Ordering::SeqCst);
    FX_HWND.store(0, Ordering::SeqCst);
    RUNNING.store(false, Ordering::SeqCst);
}

// ---------------------------------------------------------------------------
// Constants & Palette (Raycast near-black + single warm amber accent)
// ---------------------------------------------------------------------------

const CLASS_MAIN: &str = "RavenNotchWindowClass";
const CLASS_SETTINGS: &str = "RavenSettingsWindowClass";
const CLASS_THOUGHT: &str = "RavenThoughtWindowClass";
const CLASS_FX: &str = "RavenFxWindowClass";

const TIMER_ANIM: usize = 1;
const TRAY_ID: u32 = 1001;

const WM_APP_TRAY: u32 = 0x8000 + 1;
const WM_APP_STATUS: u32 = 0x8000 + 2;
const WM_APP_OUTCOME: u32 = 0x8000 + 3;
const WM_APP_DESKTOP_DONE: u32 = 0x8000 + 4;
const WM_APP_BG_UPDATE: u32 = 0x8000 + 5;
const WM_APP_FX_CLICK: u32 = 0x8000 + 6;
const WM_APP_KEYTEST: u32 = 0x8000 + 7;

const CMD_TRAY_OPEN: usize = 2001;
const CMD_TRAY_SETTINGS: usize = 2002;
const CMD_TRAY_QUIT: usize = 2003;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// Geometry (logical pixels)
const PILL_IDLE_W: f32 = 176.0;
const PILL_IDLE_H: f32 = 34.0;
const PILL_EXPANDED_W: f32 = 510.0;
const PILL_BASE_H: f32 = 106.0;
const PILL_MAX_H: f32 = 320.0;
const SHADOW_PAD_X: i32 = 14;
const SHADOW_PAD_B: i32 = 16;

const SETTINGS_W: usize = 430;
const SETTINGS_H: usize = 456;
const THOUGHT_W: usize = 390;
const THOUGHT_H: usize = 92;

// Color palette (R, G, B)
const BG_TOP: (u8, u8, u8) = (17, 17, 21);
const BG_BOTTOM: (u8, u8, u8) = (11, 11, 14);
const FIELD_BG: (u8, u8, u8) = (22, 22, 27);
const FIELD_BG_FOCUS: (u8, u8, u8) = (26, 26, 33);
const TEXT_PRIMARY: (u8, u8, u8) = (244, 244, 246);
const TEXT_SECONDARY: (u8, u8, u8) = (152, 152, 162);
const TEXT_MUTED: (u8, u8, u8) = (104, 104, 114);
const ACCENT: (u8, u8, u8) = (245, 166, 35); // Single warm amber accent
const ACCENT_BRIGHT: (u8, u8, u8) = (255, 200, 92);
const WHITE_PILL: (u8, u8, u8) = (245, 245, 247);
const DARK_INK: (u8, u8, u8) = (13, 13, 16);
const DANGER_BG: (u8, u8, u8) = (44, 20, 22);
const DANGER_TEXT: (u8, u8, u8) = (248, 113, 113);
const SUCCESS_TEXT: (u8, u8, u8) = (74, 222, 128);

// ---------------------------------------------------------------------------
// State & Models
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum OrbState {
    Idle,
    Listening,
    Working,
}

#[derive(Clone, Copy)]
struct RectF {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl RectF {
    const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
    };

    fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

struct Spring {
    val: f32,
    vel: f32,
    target: f32,
}

impl Spring {
    fn new(v: f32) -> Self {
        Self {
            val: v,
            vel: 0.0,
            target: v,
        }
    }

    fn step(&mut self, dt: f32, stiffness: f32, damping: f32) {
        let force = (self.target - self.val) * stiffness - self.vel * damping;
        self.vel += force * dt;
        self.val += self.vel * dt;
        if (self.target - self.val).abs() < 0.05 && self.vel.abs() < 0.2 {
            self.val = self.target;
            self.vel = 0.0;
        }
    }

    fn is_moving(&self) -> bool {
        (self.target - self.val).abs() > 0.05 || self.vel.abs() > 0.2
    }
}

struct OutcomePayload {
    original_input: String,
    outcome: Outcome,
}

struct DesktopDonePayload {
    text: String,
    speak: bool,
    step: String,
}

struct BgUpdatePayload {
    task_id: String,
    text: String,
    done: bool,
}

struct FxClickPayload {
    target_rect: ffi::RECT,
    start_x: f32,
    start_y: f32,
}

struct KeyTestPayload {
    result: String,
}

struct ThoughtState {
    text: String,
    started: Instant,
    write_ms: u64,
    hold_ms: u64,
    fade_ms: u64,
    active: bool,
}

struct FxState {
    active: bool,
    started: Instant,
    target: ffi::RECT,
    start_x: f32,
    start_y: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsField {
    ForegroundKey,
    BackupKey,
    LiveModel,
}

struct SettingsDraft {
    foreground_key: String,
    backup_key: String,
    live_model: String,
    voice: bool,
    thoughts: bool,
    confirm_risky: bool,
    focus: SettingsField,
    key_test_result: String,
    key_testing: bool,
    voice_anim: Spring,
    thoughts_anim: Spring,
    confirm_anim: Spring,
    // Hit boxes updated on render
    rc_fg: RectF,
    rc_bk: RectF,
    rc_model: RectF,
    rc_test: RectF,
    rc_voice: RectF,
    rc_thoughts: RectF,
    rc_confirm: RectF,
    rc_save: RectF,
    rc_kill: RectF,
    rc_close: RectF,
}

impl SettingsDraft {
    fn from_settings(s: &Settings) -> Self {
        Self {
            foreground_key: s.foreground_key.clone(),
            backup_key: s.backup_key.clone(),
            live_model: s.live_model.clone(),
            voice: s.voice,
            thoughts: s.thoughts,
            confirm_risky: s.confirm_risky,
            focus: SettingsField::ForegroundKey,
            key_test_result: String::new(),
            key_testing: false,
            voice_anim: Spring::new(if s.voice { 1.0 } else { 0.0 }),
            thoughts_anim: Spring::new(if s.thoughts { 1.0 } else { 0.0 }),
            confirm_anim: Spring::new(if s.confirm_risky { 1.0 } else { 0.0 }),
            rc_fg: RectF::ZERO,
            rc_bk: RectF::ZERO,
            rc_model: RectF::ZERO,
            rc_test: RectF::ZERO,
            rc_voice: RectF::ZERO,
            rc_thoughts: RectF::ZERO,
            rc_confirm: RectF::ZERO,
            rc_save: RectF::ZERO,
            rc_kill: RectF::ZERO,
            rc_close: RectF::ZERO,
        }
    }

    fn active_text_mut(&mut self) -> &mut String {
        match self.focus {
            SettingsField::ForegroundKey => &mut self.foreground_key,
            SettingsField::BackupKey => &mut self.backup_key,
            SettingsField::LiveModel => &mut self.live_model,
        }
    }
}

struct AppState {
    main_hwnd: ffi::HWND,
    settings_hwnd: ffi::HWND,
    thought_hwnd: ffi::HWND,
    fx_hwnd: ffi::HWND,
    tray_icon: ffi::HICON,
    screen_w: i32,
    screen_h: i32,

    settings: Settings,
    draft: SettingsDraft,
    settings_open: bool,

    expanded: bool,
    orb: OrbState,
    status_line: String,
    input: String,
    reply_text: String,
    pending_confirm: Option<String>,
    active_bg_task: Option<String>,

    // Springs for smooth notch morph
    spring_w: Spring,
    spring_h: Spring,
    spring_expand: Spring,
    hover_pill: bool,
    hover_send: bool,
    hover_gear: bool,
    hotkey_held: bool,

    // Hit boxes in main window (canvas coordinates)
    rc_send: RectF,
    rc_gear: RectF,
    rc_input: RectF,

    // Animation clock
    start_time: Instant,
    last_frame: Instant,
    last_thought_poll: Instant,

    // Sub-surfaces
    thought: ThoughtState,
    fx: FxState,

    // Reusable DIB canvases & text rasterizer
    main_canvas: LayeredCanvas,
    settings_canvas: LayeredCanvas,
    thought_canvas: LayeredCanvas,
    fx_canvas: LayeredCanvas,
    text_engine: TextEngine,
}

thread_local! {
    static APP: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

impl AppState {
    fn new(
        main_hwnd: ffi::HWND,
        settings_hwnd: ffi::HWND,
        thought_hwnd: ffi::HWND,
        fx_hwnd: ffi::HWND,
        tray_icon: ffi::HICON,
        screen_w: i32,
        screen_h: i32,
        settings: Settings,
    ) -> Self {
        let now = Instant::now();
        let draft = SettingsDraft::from_settings(&settings);
        let max_cw = (PILL_EXPANDED_W as i32) + SHADOW_PAD_X * 2;
        let max_ch = (PILL_MAX_H as i32) + SHADOW_PAD_B;

        Self {
            main_hwnd,
            settings_hwnd,
            thought_hwnd,
            fx_hwnd,
            tray_icon,
            screen_w,
            screen_h,
            settings,
            draft,
            settings_open: false,
            expanded: false,
            orb: OrbState::Idle,
            status_line: "Ready".to_string(),
            input: String::new(),
            reply_text: String::new(),
            pending_confirm: None,
            active_bg_task: None,
            spring_w: Spring::new(PILL_IDLE_W),
            spring_h: Spring::new(PILL_IDLE_H),
            spring_expand: Spring::new(0.0),
            hover_pill: false,
            hover_send: false,
            hover_gear: false,
            hotkey_held: false,
            rc_send: RectF::ZERO,
            rc_gear: RectF::ZERO,
            rc_input: RectF::ZERO,
            start_time: now,
            last_frame: now,
            last_thought_poll: now,
            thought: ThoughtState {
                text: String::new(),
                started: now,
                write_ms: 0,
                hold_ms: 0,
                fade_ms: 0,
                active: false,
            },
            fx: FxState {
                active: false,
                started: now,
                target: ffi::RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                },
                start_x: (screen_w / 2) as f32,
                start_y: PILL_IDLE_H,
            },
            main_canvas: LayeredCanvas::new(max_cw.max(1) as usize, max_ch.max(1) as usize),
            settings_canvas: LayeredCanvas::new(SETTINGS_W, SETTINGS_H),
            thought_canvas: LayeredCanvas::new(THOUGHT_W, THOUGHT_H),
            fx_canvas: LayeredCanvas::new(screen_w as usize, screen_h as usize),
            text_engine: TextEngine::new(),
        }
    }

    fn elapsed_sec(&self) -> f32 {
        self.start_time.elapsed().as_secs_f32()
    }

    fn desired_height(&mut self) -> f32 {
        if !self.expanded {
            return PILL_IDLE_H;
        }
        if self.reply_text.is_empty() {
            return PILL_BASE_H;
        }
        let max_text_w = (PILL_EXPANDED_W - 44.0) as i32;
        let line_h = 19;
        let lines = self
            .text_engine
            .wrap_lines(&self.reply_text, max_text_w, 13, 400);
        let visible_lines = lines.len().min(10).max(1) as f32;
        let reply_box_h = visible_lines * (line_h as f32) + 18.0;
        (PILL_BASE_H + reply_box_h + 10.0).min(PILL_MAX_H)
    }

    fn update_targets(&mut self) {
        if self.expanded {
            self.spring_w.target = PILL_EXPANDED_W;
            self.spring_h.target = self.desired_height();
            self.spring_expand.target = 1.0;
        } else {
            self.spring_w.target = if self.hover_pill {
                PILL_IDLE_W + 14.0
            } else {
                PILL_IDLE_W
            };
            self.spring_h.target = PILL_IDLE_H;
            self.spring_expand.target = 0.0;
        }
    }

    fn expand_and_focus(&mut self) {
        self.expanded = true;
        self.update_targets();
        unsafe {
            ffi::ShowWindow(self.main_hwnd, ffi::SW_SHOW);
            ffi::SetForegroundWindow(self.main_hwnd);
            ffi::SetFocus(self.main_hwnd);
        }
    }

    fn collapse(&mut self) {
        if self.settings_open {
            return;
        }
        self.expanded = false;
        if self.orb == OrbState::Listening {
            self.orb = OrbState::Idle;
        }
        self.update_targets();
    }

    fn open_settings(&mut self) {
        self.draft = SettingsDraft::from_settings(&self.settings);
        self.settings_open = true;
        let x = (self.screen_w - SETTINGS_W as i32) / 2;
        let y = (self.spring_h.val as i32 + 18).min((self.screen_h - SETTINGS_H as i32).max(20));
        unsafe {
            ffi::SetWindowPos(
                self.settings_hwnd,
                ffi::HWND_TOPMOST,
                x,
                y,
                SETTINGS_W as i32,
                SETTINGS_H as i32,
                ffi::SWP_SHOWWINDOW,
            );
            ffi::SetForegroundWindow(self.settings_hwnd);
            ffi::SetFocus(self.settings_hwnd);
        }
        self.render_settings();
    }

    fn close_settings(&mut self) {
        self.settings_open = false;
        unsafe {
            ffi::ShowWindow(self.settings_hwnd, ffi::SW_HIDE);
            if self.expanded {
                ffi::SetForegroundWindow(self.main_hwnd);
                ffi::SetFocus(self.main_hwnd);
            }
        }
    }

    fn submit_input(&mut self) {
        let raw = self.input.trim().to_string();
        if raw.is_empty() {
            return;
        }
        self.input.clear();
        self.expanded = true;

        // Check if answering a pending confirmation prompt.
        if let Some(original_cmd) = self.pending_confirm.take() {
            let lower = raw.to_ascii_lowercase();
            let is_yes = matches!(
                lower.as_str(),
                "y" | "yes" | "yeah" | "yep" | "sure" | "ok" | "okay" | "confirm" | "proceed" | "do it" | "go ahead"
            );
            let is_no = matches!(
                lower.as_str(),
                "n" | "no" | "nope" | "cancel" | "stop" | "abort" | "nevermind" | "never mind"
            );

            if is_yes {
                self.orb = OrbState::Working;
                self.status_line = "Executing confirmed action…".to_string();
                self.reply_text.clear();
                self.update_targets();
                spawn_handle(self.main_hwnd, self.settings.clone(), original_cmd, true);
                return;
            } else if is_no {
                self.orb = OrbState::Idle;
                self.status_line = "Cancelled".to_string();
                self.reply_text = "Action cancelled.".to_string();
                self.update_targets();
                if self.settings.voice {
                    speak_async("Action cancelled.");
                }
                return;
            }
            // Otherwise fall through and handle as a fresh command.
        }

        self.orb = OrbState::Working;
        self.status_line = "Thinking…".to_string();
        self.reply_text.clear();
        self.update_targets();
        spawn_handle(self.main_hwnd, self.settings.clone(), raw, false);
    }

    fn handle_outcome(&mut self, payload: OutcomePayload) {
        self.expanded = true;
        match payload.outcome {
            Outcome::Reply(reply) => {
                self.orb = OrbState::Idle;
                self.status_line = "Ready".to_string();
                self.reply_text = if reply.trim().is_empty() {
                    "Done.".to_string()
                } else {
                    reply.trim().to_string()
                };
                self.update_targets();
                if self.settings.voice && !self.reply_text.is_empty() {
                    speak_async(&self.reply_text);
                }
            }
            Outcome::Confirm(prompt) => {
                self.orb = OrbState::Idle;
                self.status_line = "Confirmation required".to_string();
                self.pending_confirm = Some(payload.original_input);
                let msg = if prompt.trim().is_empty() {
                    "Confirm this action? Type yes to proceed or no to cancel.".to_string()
                } else {
                    format!("{}\nType yes to confirm or no to cancel.", prompt.trim())
                };
                self.reply_text = msg.clone();
                self.update_targets();
                if self.settings.voice {
                    speak_async(&msg);
                }
            }
            Outcome::Desktop(cmd, summary) => {
                self.orb = OrbState::Working;
                self.status_line = if summary.trim().is_empty() {
                    "Acting on desktop…".to_string()
                } else {
                    summary.trim().to_string()
                };
                if !summary.trim().is_empty() {
                    self.reply_text = summary.trim().to_string();
                }
                self.update_targets();
                let start_x = (self.screen_w / 2) as f32;
                let start_y = self.spring_h.val.max(PILL_IDLE_H);
                spawn_desktop_command(
                    self.main_hwnd,
                    cmd,
                    summary,
                    self.settings.voice,
                    start_x,
                    start_y,
                );
            }
            Outcome::Background(task_id) => {
                self.orb = OrbState::Working;
                self.active_bg_task = Some(task_id.clone());
                self.status_line = "Background task running…".to_string();
                self.reply_text = format!("Background task started ({}). Polling progress…", task_id.trim());
                self.update_targets();
                spawn_background_poller(self.main_hwnd, task_id);
            }
        }
    }

    fn handle_desktop_done(&mut self, payload: DesktopDonePayload) {
        self.orb = OrbState::Idle;
        self.status_line = if payload.step.is_empty() {
            "Done".to_string()
        } else {
            payload.step
        };
        self.reply_text = payload.text.clone();
        self.expanded = true;
        self.update_targets();
        if payload.speak && !payload.text.is_empty() {
            speak_async(&payload.text);
        }
    }

    fn handle_bg_update(&mut self, payload: BgUpdatePayload) {
        if let Some(active) = &self.active_bg_task {
            if active != &payload.task_id {
                return;
            }
        }
        if payload.done {
            self.active_bg_task = None;
            self.orb = OrbState::Idle;
            self.status_line = "Background task finished".to_string();
            self.reply_text = payload.text.clone();
            self.expanded = true;
            self.update_targets();
            if self.settings.voice && !payload.text.is_empty() {
                speak_async(&payload.text);
            }
        } else {
            self.orb = OrbState::Working;
            let short = truncate_single_line(&payload.text, 54);
            self.status_line = if short.is_empty() {
                "Background task running…".to_string()
            } else {
                short
            };
            if !payload.text.trim().is_empty() {
                self.reply_text = payload.text.trim().to_string();
                self.update_targets();
            }
        }
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let dt = (now.duration_since(self.last_frame).as_secs_f32()).clamp(0.001, 0.05);
        self.last_frame = now;

        // Global push-to-talk hold detection: Ctrl + Alt + Space.
        let ctrl = unsafe { (ffi::GetAsyncKeyState(ffi::VK_CONTROL) as u16) & 0x8000 != 0 };
        let alt = unsafe { (ffi::GetAsyncKeyState(ffi::VK_MENU) as u16) & 0x8000 != 0 };
        let space = unsafe { (ffi::GetAsyncKeyState(ffi::VK_SPACE) as u16) & 0x8000 != 0 };
        let combo = ctrl && alt && space;

        if combo && !self.hotkey_held {
            self.hotkey_held = true;
            self.orb = OrbState::Listening;
            self.status_line = "Listening… (Ctrl+Alt+Space)".to_string();
            self.expand_and_focus();
        } else if !combo && self.hotkey_held {
            self.hotkey_held = false;
            if self.orb == OrbState::Listening {
                self.orb = OrbState::Idle;
                self.status_line = "Ready".to_string();
            }
        }

        // Smooth click-outside collapse (when expanded & settings not open).
        if self.expanded && !self.settings_open && !self.hotkey_held {
            let fg = unsafe { ffi::GetForegroundWindow() };
            if fg != self.main_hwnd && fg != self.settings_hwnd && !fg.is_null() {
                let lbtn = unsafe { (ffi::GetAsyncKeyState(ffi::VK_LBUTTON) as u16) & 0x8000 != 0 };
                if lbtn {
                    let mut pt = ffi::POINT { x: 0, y: 0 };
                    unsafe { ffi::GetCursorPos(&mut pt) };
                    let mut rc = ffi::RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    };
                    unsafe { ffi::GetWindowRect(self.main_hwnd, &mut rc) };
                    if pt.x < rc.left || pt.x > rc.right || pt.y < rc.top || pt.y > rc.bottom {
                        self.collapse();
                    }
                }
            }
        }

        // Step morph springs (snappy, critically damped feel).
        self.spring_w.step(dt, 280.0, 26.0);
        self.spring_h.step(dt, 260.0, 25.0);
        self.spring_expand.step(dt, 300.0, 26.0);

        // Animate main pill.
        self.render_main();

        // Animate settings toggles if open.
        if self.settings_open {
            self.draft.voice_anim.target = if self.draft.voice { 1.0 } else { 0.0 };
            self.draft.thoughts_anim.target = if self.draft.thoughts { 1.0 } else { 0.0 };
            self.draft.confirm_anim.target = if self.draft.confirm_risky { 1.0 } else { 0.0 };
            self.draft.voice_anim.step(dt, 320.0, 26.0);
            self.draft.thoughts_anim.step(dt, 320.0, 26.0);
            self.draft.confirm_anim.step(dt, 320.0, 26.0);
            self.render_settings();
        }

        // Poll & animate floating thought overlay.
        self.tick_thought(now);

        // Animate Jarvis pointer circle + lightning bolt FX overlay.
        self.tick_fx(now);
    }

    fn tick_thought(&mut self, now: Instant) {
        if !self.settings.thoughts {
            if self.thought.active {
                self.thought.active = false;
                unsafe { ffi::ShowWindow(self.thought_hwnd, ffi::SW_HIDE) };
            }
            return;
        }

        if !self.thought.active && now.duration_since(self.last_thought_poll) > Duration::from_millis(320)
        {
            self.last_thought_poll = now;
            if let Some(block) = thoughts::next_block() {
                if !block.trim().is_empty() {
                    let t = thoughts::timing(&block);
                    self.thought = ThoughtState {
                        text: block.trim().to_string(),
                        started: now,
                        write_ms: t.write_ms.max(150),
                        hold_ms: t.hold_ms.max(900),
                        fade_ms: t.fade_ms.max(350),
                        active: true,
                    };
                    let x = (self.screen_w - THOUGHT_W as i32) / 2;
                    let y = (self.spring_h.val as i32) + 14;
                    unsafe {
                        ffi::SetWindowPos(
                            self.thought_hwnd,
                            ffi::HWND_TOPMOST,
                            x,
                            y,
                            THOUGHT_W as i32,
                            THOUGHT_H as i32,
                            ffi::SWP_NOACTIVATE | ffi::SWP_SHOWWINDOW,
                        );
                    }
                }
            }
        }

        if self.thought.active {
            let elapsed = now.duration_since(self.thought.started).as_millis() as u64;
            let total = self.thought.write_ms + self.thought.hold_ms + self.thought.fade_ms;
            if elapsed >= total {
                self.thought.active = false;
                unsafe { ffi::ShowWindow(self.thought_hwnd, ffi::SW_HIDE) };
                return;
            }
            self.render_thought(elapsed);
        }
    }

    fn tick_fx(&mut self, now: Instant) {
        if !self.fx.active {
            return;
        }
        let elapsed = now.duration_since(self.fx.started).as_secs_f32();
        if elapsed >= 0.72 {
            self.fx.active = false;
            unsafe { ffi::ShowWindow(self.fx_hwnd, ffi::SW_HIDE) };
            return;
        }
        self.render_fx(elapsed);
    }

    // -----------------------------------------------------------------------
    // Main Notch / Expanded Pill Rendering
    // -----------------------------------------------------------------------

    fn render_main(&mut self) {
        let pill_w = self.spring_w.val.clamp(PILL_IDLE_W, PILL_EXPANDED_W + 4.0);
        let pill_h = self.spring_h.val.clamp(PILL_IDLE_H, PILL_MAX_H + 4.0);
        let cw = (pill_w.ceil() as i32) + SHADOW_PAD_X * 2;
        let ch = (pill_h.ceil() as i32) + SHADOW_PAD_B;
        let px = SHADOW_PAD_X as f32;
        let py = 0.0f32;
        let t = self.elapsed_sec();
        let exp = self.spring_expand.val.clamp(0.0, 1.0);

        self.main_canvas.resize_view(cw as usize, ch as usize);
        self.main_canvas.clear();

        let r_bot = 15.0 + 5.0 * exp;

        // Soft diffused shadow beneath notch (no text outside pill).
        for layer in (1..=6).rev() {
            let spread = layer as f32 * 1.9;
            let a = (20 - layer * 2).max(2) as u8;
            self.main_canvas.fill_notch(
                px - spread * 0.5,
                py,
                pill_w + spread,
                pill_h + spread * 0.75,
                r_bot + spread * 0.5,
                0,
                0,
                0,
                a,
            );
        }

        // Near-black glass vertical gradient body flush at top.
        self.main_canvas
            .fill_notch_gradient(px, py, pill_w, pill_h, r_bot, BG_TOP, BG_BOTTOM, 245);

        // Subtle inset top specular highlight.
        self.main_canvas.draw_hline_fade(
            px + 12.0,
            px + pill_w - 12.0,
            py + 1.0,
            255,
            255,
            255,
            (22.0 + 10.0 * exp) as u8,
        );

        // Hairline glass border (left, bottom, right).
        self.main_canvas.stroke_notch(
            px,
            py,
            pill_w,
            pill_h,
            r_bot,
            1.0,
            255,
            255,
            255,
            (24.0 + 8.0 * exp) as u8,
        );

        // Subtle inner rim highlight at bottom edge.
        if exp > 0.2 {
            self.main_canvas.draw_hline_fade(
                px + 28.0,
                px + pill_w - 28.0,
                py + pill_h - 1.5,
                ACCENT.0,
                ACCENT.1,
                ACCENT.2,
                (18.0 * exp) as u8,
            );
        }

        // Custom 3-state animated avatar (amber orb pulse / listening ring / working spinner arc).
        let orb_cx = px + 22.0 + 2.0 * exp;
        let orb_cy = py + if exp < 0.3 { pill_h * 0.5 } else { 24.0 };
        let orb_r = 6.2 + 0.8 * exp;
        draw_avatar(&mut self.main_canvas, orb_cx, orb_cy, orb_r, self.orb, t);

        if exp < 0.25 {
            // Idle camera-bump notch: clean compact label + quiet status dot.
            let label = match self.orb {
                OrbState::Idle => "Raven",
                OrbState::Listening => "Listening",
                OrbState::Working => "Working",
            };
            let text_a = ((1.0 - exp * 4.0).clamp(0.0, 1.0) * 235.0) as u8;
            self.text_engine.draw(
                &mut self.main_canvas,
                label,
                (orb_cx + 15.0) as i32,
                (orb_cy - 8.5) as i32,
                96,
                18,
                13,
                600,
                TEXT_PRIMARY,
                text_a,
                ffi::DT_LEFT | ffi::DT_VCENTER | ffi::DT_SINGLELINE,
            );

            // Quiet amber/grey indicator on right side.
            let dot_col = match self.orb {
                OrbState::Idle => TEXT_MUTED,
                OrbState::Listening | OrbState::Working => ACCENT,
            };
            let dot_a = if self.orb == OrbState::Idle {
                170
            } else {
                (180.0 + 70.0 * (t * 4.0).sin().abs()) as u8
            };
            self.main_canvas
                .fill_circle(px + pill_w - 18.0, orb_cy, 2.5, dot_col.0, dot_col.1, dot_col.2, dot_a);

            self.rc_gear = RectF::ZERO;
            self.rc_send = RectF::ZERO;
            self.rc_input = RectF::ZERO;
        } else {
            // Expanded sleek Raycast/Freefall pill UI.
            let content_a = (((exp - 0.25) / 0.75).clamp(0.0, 1.0) * 255.0) as u8;

            // Header title + live step/status line.
            self.text_engine.draw(
                &mut self.main_canvas,
                "Raven",
                (orb_cx + 17.0) as i32,
                (orb_cy - 11.0) as i32,
                64,
                18,
                13,
                600,
                TEXT_PRIMARY,
                content_a,
                ffi::DT_LEFT | ffi::DT_VCENTER | ffi::DT_SINGLELINE,
            );

            let status_color = match self.orb {
                OrbState::Listening | OrbState::Working => ACCENT_BRIGHT,
                OrbState::Idle => {
                    if self.pending_confirm.is_some() {
                        ACCENT
                    } else {
                        TEXT_SECONDARY
                    }
                }
            };
            let status_x = (orb_cx + 66.0) as i32;
            let status_w = ((px + pill_w - 48.0) - status_x as f32).max(40.0) as i32;
            self.text_engine.draw(
                &mut self.main_canvas,
                &truncate_single_line(&self.status_line, 44),
                status_x,
                (orb_cy - 10.0) as i32,
                status_w,
                18,
                12,
                400,
                status_color,
                content_a,
                ffi::DT_LEFT | ffi::DT_VCENTER | ffi::DT_SINGLELINE | ffi::DT_END_ELLIPSIS,
            );

            // Vector gear button on top-right.
            let gear_cx = px + pill_w - 24.0;
            let gear_cy = orb_cy;
            self.rc_gear = RectF {
                x: gear_cx - 13.0,
                y: gear_cy - 13.0,
                w: 26.0,
                h: 26.0,
            };
            if self.hover_gear {
                self.main_canvas
                    .fill_circle(gear_cx, gear_cy, 12.0, 255, 255, 255, (content_a as u16 * 22 / 255) as u8);
            }
            let gear_col = if self.hover_gear || self.settings_open {
                TEXT_PRIMARY
            } else {
                TEXT_SECONDARY
            };
            draw_vector_gear(
                &mut self.main_canvas,
                gear_cx,
                gear_cy,
                6.4,
                gear_col,
                content_a,
            );

            // Reply / answer box inside pill (shows real answer text!).
            let input_bottom_margin = 16.0;
            let input_h = 38.0;
            let input_y = py + pill_h - input_bottom_margin - input_h;

            if !self.reply_text.is_empty() && pill_h > PILL_BASE_H + 14.0 {
                let rx = px + 16.0;
                let ry = py + 44.0;
                let rw = pill_w - 32.0;
                let rh = (input_y - ry - 10.0).max(24.0);

                // Subtle inset card for reply text.
                self.main_canvas
                    .fill_rounded_rect(rx, ry, rw, rh, 10.0, 255, 255, 255, (content_a as u16 * 10 / 255) as u8);
                self.main_canvas.stroke_rounded_rect(
                    rx,
                    ry,
                    rw,
                    rh,
                    10.0,
                    1.0,
                    if self.pending_confirm.is_some() {
                        ACCENT.0
                    } else {
                        255
                    },
                    if self.pending_confirm.is_some() {
                        ACCENT.1
                    } else {
                        255
                    },
                    if self.pending_confirm.is_some() {
                        ACCENT.2
                    } else {
                        255
                    },
                    (content_a as u16 * if self.pending_confirm.is_some() { 95 } else { 18 } / 255)
                        as u8,
                );

                self.text_engine.draw(
                    &mut self.main_canvas,
                    &self.reply_text,
                    (rx + 12.0) as i32,
                    (ry + 8.0) as i32,
                    (rw - 24.0) as i32,
                    (rh - 16.0) as i32,
                    13,
                    400,
                    TEXT_PRIMARY,
                    content_a,
                    ffi::DT_LEFT | ffi::DT_TOP | ffi::DT_WORDBREAK | ffi::DT_END_ELLIPSIS,
                );
            }

            // Input bar: dark field + blinking caret + crisp white Send pill.
            let send_w = 68.0;
            let gap = 8.0;
            let ix = px + 16.0;
            let iw = pill_w - 32.0 - send_w - gap;

            self.rc_input = RectF {
                x: ix,
                y: input_y,
                w: iw,
                h: input_h,
            };
            self.main_canvas.fill_rounded_rect(
                ix,
                input_y,
                iw,
                input_h,
                11.0,
                FIELD_BG.0,
                FIELD_BG.1,
                FIELD_BG.2,
                content_a,
            );
            let field_border_col = if self.orb == OrbState::Listening {
                ACCENT
            } else {
                (255, 255, 255)
            };
            let field_border_a = if self.orb == OrbState::Listening {
                125
            } else {
                26
            };
            self.main_canvas.stroke_rounded_rect(
                ix,
                input_y,
                iw,
                input_h,
                11.0,
                1.0,
                field_border_col.0,
                field_border_col.1,
                field_border_col.2,
                (content_a as u16 * field_border_a / 255) as u8,
            );

            // Placeholder or typed input + blinking caret.
            let text_x = (ix + 13.0) as i32;
            let text_max_w = (iw - 26.0) as i32;
            let text_y = (input_y + 1.0) as i32;
            let caret_on = ((t * 2.0) as i32) % 2 == 0;

            if self.input.is_empty() {
                let placeholder = if self.pending_confirm.is_some() {
                    "Type yes to confirm, or no to cancel…"
                } else {
                    "Ask Raven anything… (Ctrl+Alt+Space)"
                };
                self.text_engine.draw(
                    &mut self.main_canvas,
                    placeholder,
                    text_x,
                    text_y,
                    text_max_w,
                    input_h as i32,
                    13,
                    400,
                    TEXT_MUTED,
                    content_a,
                    ffi::DT_LEFT | ffi::DT_VCENTER | ffi::DT_SINGLELINE,
                );
                if caret_on && exp > 0.8 && !self.settings_open {
                    self.main_canvas.fill_rounded_rect(
                        text_x as f32 - 1.0,
                        input_y + 10.0,
                        1.6,
                        input_h - 20.0,
                        0.8,
                        ACCENT.0,
                        ACCENT.1,
                        ACCENT.2,
                        content_a,
                    );
                }
            } else {
                let visible = tail_to_fit(&mut self.text_engine, &self.input, text_max_w - 6, 13, 400);
                self.text_engine.draw(
                    &mut self.main_canvas,
                    &visible,
                    text_x,
                    text_y,
                    text_max_w,
                    input_h as i32,
                    13,
                    400,
                    TEXT_PRIMARY,
                    content_a,
                    ffi::DT_LEFT | ffi::DT_VCENTER | ffi::DT_SINGLELINE,
                );
                if caret_on && exp > 0.8 && !self.settings_open {
                    let tw = self.text_engine.measure_width(&visible, 13, 400);
                    let cx = (text_x + tw + 2).min(text_x + text_max_w);
                    self.main_canvas.fill_rounded_rect(
                        cx as f32,
                        input_y + 10.0,
                        1.6,
                        input_h - 20.0,
                        0.8,
                        ACCENT.0,
                        ACCENT.1,
                        ACCENT.2,
                        content_a,
                    );
                }
            }

            // Crisp white Send pill button.
            let sx = ix + iw + gap;
            self.rc_send = RectF {
                x: sx,
                y: input_y,
                w: send_w,
                h: input_h,
            };
            let btn_rgb = if self.hover_send {
                (255, 255, 255)
            } else {
                WHITE_PILL
            };
            self.main_canvas.fill_rounded_rect(
                sx,
                input_y,
                send_w,
                input_h,
                11.0,
                btn_rgb.0,
                btn_rgb.1,
                btn_rgb.2,
                content_a,
            );
            self.text_engine.draw(
                &mut self.main_canvas,
                "Send",
                sx as i32,
                (input_y + 1.0) as i32,
                send_w as i32,
                input_h as i32,
                13,
                600,
                DARK_INK,
                content_a,
                ffi::DT_CENTER | ffi::DT_VCENTER | ffi::DT_SINGLELINE,
            );
        }

        let win_x = (self.screen_w - cw) / 2;
        self.main_canvas.present(self.main_hwnd, win_x, 0);
    }

    // -----------------------------------------------------------------------
    // Modern Custom Black-Glass Settings Window
    // -----------------------------------------------------------------------

    fn render_settings(&mut self) {
        let w = SETTINGS_W as f32;
        let h = SETTINGS_H as f32;
        let t = self.elapsed_sec();
        let caret_on = ((t * 2.0) as i32) % 2 == 0;

        self.settings_canvas.resize_view(SETTINGS_W, SETTINGS_H);
        self.settings_canvas.clear();

        let pad = 10.0;
        let bx = pad;
        let by = pad;
        let bw = w - pad * 2.0;
        let bh = h - pad * 2.0;

        // Soft drop shadow.
        for layer in (1..=5).rev() {
            let s = layer as f32 * 2.0;
            self.settings_canvas.fill_rounded_rect(
                bx - s * 0.5,
                by - s * 0.25 + 3.0,
                bw + s,
                bh + s * 0.7,
                18.0 + s * 0.4,
                0,
                0,
                0,
                (26 - layer * 4).max(3) as u8,
            );
        }

        // Black glass card.
        self.settings_canvas
            .fill_rounded_rect_gradient(bx, by, bw, bh, 16.0, (19, 19, 24), (11, 11, 14), 248);
        self.settings_canvas
            .draw_hline_fade(bx + 18.0, bx + bw - 18.0, by + 1.0, 255, 255, 255, 34);
        self.settings_canvas
            .stroke_rounded_rect(bx, by, bw, bh, 16.0, 1.0, 255, 255, 255, 28);

        // Header.
        self.text_engine.draw(
            &mut self.settings_canvas,
            "Settings",
            (bx + 22.0) as i32,
            (by + 16.0) as i32,
            200,
            24,
            16,
            600,
            TEXT_PRIMARY,
            255,
            ffi::DT_LEFT | ffi::DT_VCENTER | ffi::DT_SINGLELINE,
        );
        self.draft.rc_close = RectF {
            x: bx + bw - 42.0,
            y: by + 14.0,
            w: 28.0,
            h: 28.0,
        };
        draw_close_x(
            &mut self.settings_canvas,
            bx + bw - 28.0,
            by + 28.0,
            5.0,
            TEXT_SECONDARY,
            220,
        );

        // Hairline divider.
        self.settings_canvas
            .draw_hline_fade(bx + 18.0, bx + bw - 18.0, by + 50.0, 255, 255, 255, 18);

        let fx = bx + 22.0;
        let fw = bw - 44.0;
        let mut cy = by + 62.0;

        // Foreground API Key + Test key button.
        self.text_engine.draw(
            &mut self.settings_canvas,
            "Foreground API Key",
            fx as i32,
            cy as i32,
            220,
            16,
            12,
            500,
            TEXT_SECONDARY,
            240,
            ffi::DT_LEFT | ffi::DT_VCENTER | ffi::DT_SINGLELINE,
        );
        cy += 21.0;

        let test_w = 82.0;
        let fg_w = fw - test_w - 8.0;
        self.draft.rc_fg = RectF {
            x: fx,
            y: cy,
            w: fg_w,
            h: 34.0,
        };
        draw_settings_field(
            &mut self.settings_canvas,
            &mut self.text_engine,
            self.draft.rc_fg,
            &mask_key(&self.draft.foreground_key),
            "sk-… / API key",
            self.draft.focus == SettingsField::ForegroundKey,
            caret_on,
        );

        self.draft.rc_test = RectF {
            x: fx + fg_w + 8.0,
            y: cy,
            w: test_w,
            h: 34.0,
        };
        self.settings_canvas.fill_rounded_rect(
            self.draft.rc_test.x,
            self.draft.rc_test.y,
            self.draft.rc_test.w,
            self.draft.rc_test.h,
            9.0,
            34,
            34,
            42,
            255,
        );
        self.settings_canvas.stroke_rounded_rect(
            self.draft.rc_test.x,
            self.draft.rc_test.y,
            self.draft.rc_test.w,
            self.draft.rc_test.h,
            9.0,
            1.0,
            ACCENT.0,
            ACCENT.1,
            ACCENT.2,
            95,
        );
        self.text_engine.draw(
            &mut self.settings_canvas,
            if self.draft.key_testing {
                "Testing…"
            } else {
                "Test key"
            },
            self.draft.rc_test.x as i32,
            self.draft.rc_test.y as i32,
            self.draft.rc_test.w as i32,
            self.draft.rc_test.h as i32,
            12,
            600,
            ACCENT_BRIGHT,
            255,
            ffi::DT_CENTER | ffi::DT_VCENTER | ffi::DT_SINGLELINE,
        );

        cy += 38.0;
        if !self.draft.key_test_result.is_empty() {
            let lower = self.draft.key_test_result.to_ascii_lowercase();
            let res_col = if lower.contains("ok") || lower.contains("valid") || lower.contains("success")
            {
                SUCCESS_TEXT
            } else if lower.contains("fail") || lower.contains("err") || lower.contains("invalid") {
                DANGER_TEXT
            } else {
                ACCENT_BRIGHT
            };
            self.text_engine.draw(
                &mut self.settings_canvas,
                &truncate_single_line(&self.draft.key_test_result, 58),
                fx as i32,
                cy as i32,
                fw as i32,
                16,
                11,
                400,
                res_col,
                240,
                ffi::DT_LEFT | ffi::DT_VCENTER | ffi::DT_SINGLELINE,
            );
            cy += 18.0;
        } else {
            cy += 6.0;
        }

        // Backup API Key.
        self.text_engine.draw(
            &mut self.settings_canvas,
            "Backup API Key",
            fx as i32,
            cy as i32,
            220,
            16,
            12,
            500,
            TEXT_SECONDARY,
            240,
            ffi::DT_LEFT | ffi::DT_VCENTER | ffi::DT_SINGLELINE,
        );
        cy += 21.0;
        self.draft.rc_bk = RectF {
            x: fx,
            y: cy,
            w: fw,
            h: 34.0,
        };
        draw_settings_field(
            &mut self.settings_canvas,
            &mut self.text_engine,
            self.draft.rc_bk,
            &mask_key(&self.draft.backup_key),
            "Optional backup key",
            self.draft.focus == SettingsField::BackupKey,
            caret_on,
        );
        cy += 46.0;

        // Live Model.
        self.text_engine.draw(
            &mut self.settings_canvas,
            "Live Model",
            fx as i32,
            cy as i32,
            220,
            16,
            12,
            500,
            TEXT_SECONDARY,
            240,
            ffi::DT_LEFT | ffi::DT_VCENTER | ffi::DT_SINGLELINE,
        );
        cy += 21.0;
        self.draft.rc_model = RectF {
            x: fx,
            y: cy,
            w: fw,
            h: 34.0,
        };
        draw_settings_field(
            &mut self.settings_canvas,
            &mut self.text_engine,
            self.draft.rc_model,
            &self.draft.live_model,
            "gemini-2.5-flash",
            self.draft.focus == SettingsField::LiveModel,
            caret_on,
        );
        cy += 50.0;

        // iOS-style toggles.
        self.draft.rc_voice = RectF {
            x: fx,
            y: cy,
            w: fw,
            h: 34.0,
        };
        draw_toggle_row(
            &mut self.settings_canvas,
            &mut self.text_engine,
            self.draft.rc_voice,
            "Voice replies",
            "Speak answers silently via Windows TTS",
            self.draft.voice_anim.val.clamp(0.0, 1.0),
        );
        cy += 42.0;

        self.draft.rc_thoughts = RectF {
            x: fx,
            y: cy,
            w: fw,
            h: 34.0,
        };
        draw_toggle_row(
            &mut self.settings_canvas,
            &mut self.text_engine,
            self.draft.rc_thoughts,
            "Thought overlay",
            "Show subtle fading reasoning cards",
            self.draft.thoughts_anim.val.clamp(0.0, 1.0),
        );
        cy += 42.0;

        self.draft.rc_confirm = RectF {
            x: fx,
            y: cy,
            w: fw,
            h: 34.0,
        };
        draw_toggle_row(
            &mut self.settings_canvas,
            &mut self.text_engine,
            self.draft.rc_confirm,
            "Confirm risky actions",
            "Ask before destructive commands",
            self.draft.confirm_anim.val.clamp(0.0, 1.0),
        );

        // Footer divider & Kill / Save buttons.
        let btn_y = by + bh - 50.0;
        self.settings_canvas
            .draw_hline_fade(bx + 18.0, bx + bw - 18.0, btn_y - 12.0, 255, 255, 255, 16);

        self.draft.rc_kill = RectF {
            x: fx,
            y: btn_y,
            w: 84.0,
            h: 34.0,
        };
        self.settings_canvas.fill_rounded_rect(
            self.draft.rc_kill.x,
            self.draft.rc_kill.y,
            self.draft.rc_kill.w,
            self.draft.rc_kill.h,
            10.0,
            DANGER_BG.0,
            DANGER_BG.1,
            DANGER_BG.2,
            255,
        );
        self.settings_canvas.stroke_rounded_rect(
            self.draft.rc_kill.x,
            self.draft.rc_kill.y,
            self.draft.rc_kill.w,
            self.draft.rc_kill.h,
            10.0,
            1.0,
            DANGER_TEXT.0,
            DANGER_TEXT.1,
            DANGER_TEXT.2,
            90,
        );
        self.text_engine.draw(
            &mut self.settings_canvas,
            "Kill",
            self.draft.rc_kill.x as i32,
            self.draft.rc_kill.y as i32,
            self.draft.rc_kill.w as i32,
            self.draft.rc_kill.h as i32,
            13,
            600,
            DANGER_TEXT,
            255,
            ffi::DT_CENTER | ffi::DT_VCENTER | ffi::DT_SINGLELINE,
        );

        self.draft.rc_save = RectF {
            x: fx + fw - 96.0,
            y: btn_y,
            w: 96.0,
            h: 34.0,
        };
        self.settings_canvas.fill_rounded_rect(
            self.draft.rc_save.x,
            self.draft.rc_save.y,
            self.draft.rc_save.w,
            self.draft.rc_save.h,
            10.0,
            WHITE_PILL.0,
            WHITE_PILL.1,
            WHITE_PILL.2,
            255,
        );
        self.text_engine.draw(
            &mut self.settings_canvas,
            "Save",
            self.draft.rc_save.x as i32,
            self.draft.rc_save.y as i32,
            self.draft.rc_save.w as i32,
            self.draft.rc_save.h as i32,
            13,
            600,
            DARK_INK,
            255,
            ffi::DT_CENTER | ffi::DT_VCENTER | ffi::DT_SINGLELINE,
        );

        let win_x = (self.screen_w - SETTINGS_W as i32) / 2;
        let win_y = (self.spring_h.val as i32 + 18).min((self.screen_h - SETTINGS_H as i32).max(20));
        self.settings_canvas
            .present(self.settings_hwnd, win_x, win_y);
    }

    // -----------------------------------------------------------------------
    // Subtle Fading Thought Overlay
    // -----------------------------------------------------------------------

    fn render_thought(&mut self, elapsed_ms: u64) {
        let w = THOUGHT_W as f32;
        let h = THOUGHT_H as f32;
        let write_ms = self.thought.write_ms;
        let hold_ms = self.thought.hold_ms;
        let fade_ms = self.thought.fade_ms;

        let alpha = if elapsed_ms < write_ms {
            ((elapsed_ms as f32) / (write_ms.min(220) as f32)).clamp(0.0, 1.0)
        } else if elapsed_ms < write_ms + hold_ms {
            1.0
        } else {
            let f = (elapsed_ms - write_ms - hold_ms) as f32 / (fade_ms as f32);
            (1.0 - f).clamp(0.0, 1.0)
        };

        let visible_chars = if elapsed_ms < write_ms {
            let total = self.thought.text.chars().count();
            let ratio = (elapsed_ms as f32 / write_ms as f32).clamp(0.0, 1.0);
            ((total as f32) * ratio).ceil() as usize
        } else {
            self.thought.text.chars().count()
        };
        let snippet: String = self.thought.text.chars().take(visible_chars).collect();

        self.thought_canvas.resize_view(THOUGHT_W, THOUGHT_H);
        self.thought_canvas.clear();

        let bg_a = (alpha * 218.0) as u8;
        let brd_a = (alpha * 26.0) as u8;
        let txt_a = (alpha * 215.0) as u8;

        self.thought_canvas
            .fill_rounded_rect(6.0, 4.0, w - 12.0, h - 10.0, 13.0, 12, 12, 15, bg_a);
        self.thought_canvas
            .stroke_rounded_rect(6.0, 4.0, w - 12.0, h - 10.0, 13.0, 1.0, 255, 255, 255, brd_a);
        self.thought_canvas
            .fill_circle(22.0, 24.0, 3.0, ACCENT.0, ACCENT.1, ACCENT.2, (alpha * 220.0) as u8);

        self.text_engine.draw(
            &mut self.thought_canvas,
            &snippet,
            34,
            14,
            (w - 52.0) as i32,
            (h - 28.0) as i32,
            12,
            400,
            TEXT_SECONDARY,
            txt_a,
            ffi::DT_LEFT | ffi::DT_TOP | ffi::DT_WORDBREAK | ffi::DT_END_ELLIPSIS,
        );

        let x = (self.screen_w - THOUGHT_W as i32) / 2;
        let y = (self.spring_h.val as i32) + 14;
        self.thought_canvas.present(self.thought_hwnd, x, y);
    }

    // -----------------------------------------------------------------------
    // Jarvis Pointer Circle + Amber Lightning Bolt FX Overlay
    // -----------------------------------------------------------------------

    fn render_fx(&mut self, elapsed: f32) {
        let dur = 0.72f32;
        let p = (elapsed / dur).clamp(0.0, 1.0);
        let fade = if p < 0.2 {
            p / 0.2
        } else {
            (1.0 - (p - 0.2) / 0.8).clamp(0.0, 1.0)
        };

        self.fx_canvas
            .resize_view(self.screen_w as usize, self.screen_h as usize);
        self.fx_canvas.clear();

        let tr = self.fx.target;
        let cx = ((tr.left + tr.right) as f32) * 0.5;
        let cy = ((tr.top + tr.bottom) as f32) * 0.5;
        let rad = (((tr.right - tr.left).max(tr.bottom - tr.top) as f32) * 0.5 + 10.0)
            .clamp(22.0, 160.0);

        // Animated Jarvis-style targeting rings around exact target control.
        let pulse = 1.0 + 0.14 * (p * std::f32::consts::PI).sin();
        self.fx_canvas.stroke_circle(
            cx,
            cy,
            rad * pulse,
            2.4,
            ACCENT.0,
            ACCENT.1,
            ACCENT.2,
            (fade * 235.0) as u8,
        );
        self.fx_canvas.stroke_arc(
            cx,
            cy,
            rad * pulse + 7.0,
            elapsed * 5.0,
            elapsed * 5.0 + 2.1,
            2.0,
            ACCENT_BRIGHT.0,
            ACCENT_BRIGHT.1,
            ACCENT_BRIGHT.2,
            (fade * 200.0) as u8,
        );
        self.fx_canvas.stroke_arc(
            cx,
            cy,
            rad * pulse + 7.0,
            elapsed * 5.0 + std::f32::consts::PI,
            elapsed * 5.0 + std::f32::consts::PI + 2.1,
            2.0,
            ACCENT_BRIGHT.0,
            ACCENT_BRIGHT.1,
            ACCENT_BRIGHT.2,
            (fade * 200.0) as u8,
        );

        // Crisp lightning bolt from Raven pill down to target center.
        let bolt_fade = (1.0 - p / 0.48).clamp(0.0, 1.0);
        if bolt_fade > 0.01 {
            let sx = self.fx.start_x;
            let sy = self.fx.start_y;
            let steps = 8;
            let mut prev_x = sx;
            let mut prev_y = sy;
            for i in 1..=steps {
                let frac = i as f32 / steps as f32;
                let mut nx = sx + (cx - sx) * frac;
                let mut ny = sy + (cy - sy) * frac;
                if i < steps {
                    let jitter = ((i as f32 * 13.7 + 4.1).sin()) * 18.0;
                    let perp = ((i as f32 * 7.3).cos()) * 8.0;
                    nx += jitter;
                    ny += perp;
                }
                // Soft outer amber glow.
                self.fx_canvas.draw_line(
                    prev_x,
                    prev_y,
                    nx,
                    ny,
                    5.5,
                    ACCENT.0,
                    ACCENT.1,
                    ACCENT.2,
                    (bolt_fade * 95.0) as u8,
                );
                // Crisp white-hot core.
                self.fx_canvas.draw_line(
                    prev_x,
                    prev_y,
                    nx,
                    ny,
                    2.0,
                    255,
                    244,
                    210,
                    (bolt_fade * 245.0) as u8,
                );
                prev_x = nx;
                prev_y = ny;
            }
        }

        self.fx_canvas.present(self.fx_hwnd, 0, 0);
    }
}

// ---------------------------------------------------------------------------
// Background Workers (NEVER block UI thread!)
// ---------------------------------------------------------------------------

fn spawn_handle(hwnd: ffi::HWND, settings: Settings, input: String, confirmed: bool) {
    let hwnd_val = hwnd as isize;
    thread::spawn(move || {
        let outcome = brain::handle(&settings, &input, confirmed);
        let payload = Box::new(OutcomePayload {
            original_input: input,
            outcome,
        });
        unsafe {
            ffi::PostMessageW(
                hwnd_val as ffi::HWND,
                WM_APP_OUTCOME,
                0,
                Box::into_raw(payload) as ffi::LPARAM,
            );
        }
    });
}

fn spawn_desktop_command(
    hwnd: ffi::HWND,
    cmd: RavenCommand,
    summary: String,
    voice: bool,
    start_x: f32,
    start_y: f32,
) {
    let hwnd_val = hwnd as isize;
    thread::spawn(move || {
        let (step, text, speak) = match cmd {
            RavenCommand::Click(target) => {
                set_status(&format!("Finding \"{}\"…", target));
                match find_target_rect(&target) {
                    Some((rect, found_title)) => {
                        let fx = Box::new(FxClickPayload {
                            target_rect: rect,
                            start_x,
                            start_y,
                        });
                        unsafe {
                            ffi::PostMessageW(
                                hwnd_val as ffi::HWND,
                                WM_APP_FX_CLICK,
                                0,
                                Box::into_raw(fx) as ffi::LPARAM,
                            );
                        }
                        // Brief pause so the lightning bolt & Jarvis ring lock onto target.
                        thread::sleep(Duration::from_millis(220));
                        let cx = (rect.left + rect.right) / 2;
                        let cy = (rect.top + rect.bottom) / 2;
                        unsafe {
                            ffi::SetCursorPos(cx, cy);
                            ffi::mouse_event(ffi::MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
                            thread::sleep(Duration::from_millis(25));
                            ffi::mouse_event(ffi::MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
                        }
                        let msg = if summary.trim().is_empty() {
                            format!("Clicked \"{}\".", found_title)
                        } else {
                            format!("{} (\"{}\")", summary.trim(), found_title)
                        };
                        ("Clicked".to_string(), msg, voice)
                    }
                    None => (
                        "Target not found".to_string(),
                        format!("Could not find a visible window or control matching \"{}\".", target),
                        voice,
                    ),
                }
            }
            RavenCommand::Open(target) => {
                set_status(&format!("Opening {}…", target));
                let verb = wide("open");
                let file = wide(&target);
                let res = unsafe {
                    ffi::ShellExecuteW(
                        null_mut(),
                        verb.as_ptr(),
                        file.as_ptr(),
                        null(),
                        null(),
                        ffi::SW_SHOWNORMAL,
                    )
                } as isize;
                if res > 32 {
                    let msg = if summary.trim().is_empty() {
                        format!("Opened {}.", target)
                    } else {
                        summary
                    };
                    ("Opened".to_string(), msg, voice)
                } else {
                    (
                        "Open failed".to_string(),
                        format!("Windows could not open \"{}\" (code {}).", target, res),
                        voice,
                    )
                }
            }
            RavenCommand::Delete(target) => {
                let p = Path::new(&target);
                let res = if p.is_dir() {
                    std::fs::remove_dir_all(p)
                } else {
                    std::fs::remove_file(p)
                };
                match res {
                    Ok(()) => ("Deleted".to_string(), format!("Deleted {}.", target), voice),
                    Err(e) => (
                        "Delete failed".to_string(),
                        format!("Could not delete \"{}\": {}", target, e),
                        voice,
                    ),
                }
            }
            RavenCommand::Time => {
                let mut st: ffi::SYSTEMTIME = unsafe { zeroed() };
                unsafe { ffi::GetLocalTime(&mut st) };
                let (h12, ampm) = match st.w_hour {
                    0 => (12, "AM"),
                    1..=11 => (st.w_hour, "AM"),
                    12 => (12, "PM"),
                    _ => (st.w_hour - 12, "PM"),
                };
                let msg = format!(
                    "It is {}:{:02} {} ({:04}-{:02}-{:02}).",
                    h12, st.w_minute, ampm, st.w_year, st.w_month, st.w_day
                );
                ("Time".to_string(), msg, voice)
            }
            RavenCommand::Calculate(expr) => {
                let msg = if let Some(val) = eval_arithmetic(&expr) {
                    let formatted = if (val - val.round()).abs() < 1e-9 && val.abs() < 1e15 {
                        format!("{:.0}", val)
                    } else {
                        format!("{}", val)
                    };
                    format!("{} = {}", expr.trim(), formatted)
                } else if !summary.trim().is_empty() {
                    summary
                } else {
                    format!("Could not evaluate \"{}\".", expr)
                };
                ("Calculated".to_string(), msg, voice)
            }
            RavenCommand::Note(note_text) => {
                let home = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".to_string());
                let path = Path::new(&home).join("RavenNotes.txt");
                let mut st: ffi::SYSTEMTIME = unsafe { zeroed() };
                unsafe { ffi::GetLocalTime(&mut st) };
                let line = format!(
                    "[{:04}-{:02}-{:02} {:02}:{:02}] {}\n",
                    st.w_year, st.w_month, st.w_day, st.w_hour, st.w_minute, note_text
                );
                let ok = OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&path)
                    .and_then(|mut f| f.write_all(line.as_bytes()))
                    .is_ok();
                if ok {
                    ("Note saved".to_string(), format!("Saved note: {}", note_text), voice)
                } else {
                    ("Note failed".to_string(), "Could not write note file.".to_string(), voice)
                }
            }
            RavenCommand::Chat(msg) => {
                let answer = if !msg.trim().is_empty() {
                    msg
                } else if !summary.trim().is_empty() {
                    summary
                } else {
                    "Ready.".to_string()
                };
                ("Ready".to_string(), answer, voice)
            }
        };

        let payload = Box::new(DesktopDonePayload { step, text, speak });
        unsafe {
            ffi::PostMessageW(
                hwnd_val as ffi::HWND,
                WM_APP_DESKTOP_DONE,
                0,
                Box::into_raw(payload) as ffi::LPARAM,
            );
        }
    });
}

fn spawn_background_poller(hwnd: ffi::HWND, task_id: String) {
    let hwnd_val = hwnd as isize;
    thread::spawn(move || {
        let mut last_seen = String::new();
        for _ in 0..300 {
            thread::sleep(Duration::from_millis(900));
            let cp = brain::read_checkpoint(&task_id);
            let trimmed = cp.trim().to_string();
            let lower = trimmed.to_ascii_lowercase();
            let is_done = lower.contains("done")
                || lower.contains("complete")
                || lower.contains("finished")
                || lower.contains("parked")
                || lower.contains("failed")
                || lower.contains("error")
                || lower.contains("cancelled")
                || lower.contains("canceled");

            if trimmed != last_seen || is_done {
                last_seen = trimmed.clone();
                let payload = Box::new(BgUpdatePayload {
                    task_id: task_id.clone(),
                    text: if trimmed.is_empty() {
                        "Background task finished.".to_string()
                    } else {
                        trimmed
                    },
                    done: is_done,
                });
                unsafe {
                    ffi::PostMessageW(
                        hwnd_val as ffi::HWND,
                        WM_APP_BG_UPDATE,
                        0,
                        Box::into_raw(payload) as ffi::LPARAM,
                    );
                }
                if is_done {
                    return;
                }
            }
        }
        let payload = Box::new(BgUpdatePayload {
            task_id,
            text: if last_seen.is_empty() {
                "Background task timed out.".to_string()
            } else {
                last_seen
            },
            done: true,
        });
        unsafe {
            ffi::PostMessageW(
                hwnd_val as ffi::HWND,
                WM_APP_BG_UPDATE,
                0,
                Box::into_raw(payload) as ffi::LPARAM,
            );
        }
    });
}

fn speak_async(text: &str) {
    let clean: String = text
        .chars()
        .take(500)
        .map(|c| match c {
            '\n' | '\r' | '\t' => ' ',
            '\'' => ' ',
            _ => c,
        })
        .collect();
    if clean.trim().is_empty() {
        return;
    }
    thread::spawn(move || {
        let script = format!(
            "Add-Type -AssemblyName System.Speech; \
             $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
             $s.Rate = 1; \
             $s.Speak('{}')",
            clean
        );
        let _ = ProcCommand::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    });
}

// ---------------------------------------------------------------------------
// Window / Control Finder for Desktop::Click
// ---------------------------------------------------------------------------

struct SearchState {
    needle: String,
    skip_hwnds: [isize; 4],
    best: Option<(i32, ffi::RECT, String)>,
}

fn find_target_rect(target: &str) -> Option<(ffi::RECT, String)> {
    let needle = target.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return None;
    }
    let mut state = SearchState {
        needle,
        skip_hwnds: [
            MAIN_HWND.load(Ordering::Relaxed),
            SETTINGS_HWND.load(Ordering::Relaxed),
            THOUGHT_HWND.load(Ordering::Relaxed),
            FX_HWND.load(Ordering::Relaxed),
        ],
        best: None,
    };
    unsafe {
        ffi::EnumWindows(
            Some(enum_window_proc),
            (&mut state as *mut SearchState) as ffi::LPARAM,
        );
    }
    state.best.map(|(_, rect, title)| (rect, title))
}

unsafe extern "system" fn enum_window_proc(hwnd: ffi::HWND, lparam: ffi::LPARAM) -> ffi::BOOL {
    let state = &mut *(lparam as *mut SearchState);
    let hval = hwnd as isize;
    if state.skip_hwnds.contains(&hval) {
        return 1;
    }
    if ffi::IsWindowVisible(hwnd) == 0 {
        return 1;
    }

    score_hwnd(hwnd, state, false);
    ffi::EnumChildWindows(hwnd, Some(enum_child_proc), lparam);
    1
}

unsafe extern "system" fn enum_child_proc(hwnd: ffi::HWND, lparam: ffi::LPARAM) -> ffi::BOOL {
    let state = &mut *(lparam as *mut SearchState);
    if ffi::IsWindowVisible(hwnd) != 0 {
        score_hwnd(hwnd, state, true);
    }
    1
}

unsafe fn score_hwnd(hwnd: ffi::HWND, state: &mut SearchState, is_child: bool) {
    let len = ffi::GetWindowTextLengthW(hwnd);
    if len <= 0 || len > 256 {
        return;
    }
    let mut buf = vec![0u16; (len + 1) as usize];
    let got = ffi::GetWindowTextW(hwnd, buf.as_mut_ptr(), len + 1);
    if got <= 0 {
        return;
    }
    let title = String::from_utf16_lossy(&buf[..got as usize])
        .trim()
        .to_string();
    if title.is_empty() {
        return;
    }
    let lower = title.to_ascii_lowercase();
    let mut score = if lower == state.needle {
        1000
    } else if lower.starts_with(&state.needle) {
        700
    } else if lower.contains(&state.needle) {
        450
    } else {
        return;
    };

    if is_child {
        score += 120;
    }

    let mut rect = ffi::RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if ffi::GetWindowRect(hwnd, &mut rect) == 0 {
        return;
    }
    let rw = rect.right - rect.left;
    let rh = rect.bottom - rect.top;
    if rw < 6 || rh < 6 {
        return;
    }
    // Prefer compact specific controls slightly when scores tie.
    if rw < 320 && rh < 120 {
        score += 40;
    }

    match &state.best {
        Some((best_score, _, _)) if *best_score >= score => {}
        _ => state.best = Some((score, rect, title)),
    }
}

// ---------------------------------------------------------------------------
// Safe Arithmetic Parser (for Command::Calculate)
// ---------------------------------------------------------------------------

fn eval_arithmetic(expr: &str) -> Option<f64> {
    let s: Vec<char> = expr.chars().filter(|c| !c.is_whitespace()).collect();
    if s.is_empty() {
        return None;
    }
    let mut pos = 0;
    let val = parse_expr(&s, &mut pos)?;
    if pos == s.len() && val.is_finite() {
        Some(val)
    } else {
        None
    }
}

fn parse_expr(s: &[char], pos: &mut usize) -> Option<f64> {
    let mut v = parse_term(s, pos)?;
    while *pos < s.len() {
        match s[*pos] {
            '+' => {
                *pos += 1;
                v += parse_term(s, pos)?;
            }
            '-' => {
                *pos += 1;
                v -= parse_term(s, pos)?;
            }
            _ => break,
        }
    }
    Some(v)
}

fn parse_term(s: &[char], pos: &mut usize) -> Option<f64> {
    let mut v = parse_factor(s, pos)?;
    while *pos < s.len() {
        match s[*pos] {
            '*' => {
                *pos += 1;
                v *= parse_factor(s, pos)?;
            }
            '/' => {
                *pos += 1;
                let rhs = parse_factor(s, pos)?;
                if rhs.abs() < 1e-15 {
                    return None;
                }
                v /= rhs;
            }
            _ => break,
        }
    }
    Some(v)
}

fn parse_factor(s: &[char], pos: &mut usize) -> Option<f64> {
    if *pos >= s.len() {
        return None;
    }
    if s[*pos] == '-' {
        *pos += 1;
        return Some(-parse_factor(s, pos)?);
    }
    if s[*pos] == '+' {
        *pos += 1;
        return parse_factor(s, pos);
    }
    if s[*pos] == '(' {
        *pos += 1;
        let v = parse_expr(s, pos)?;
        if *pos < s.len() && s[*pos] == ')' {
            *pos += 1;
            return Some(v);
        }
        return None;
    }
    let start = *pos;
    while *pos < s.len() && (s[*pos].is_ascii_digit() || s[*pos] == '.') {
        *pos += 1;
    }
    if *pos == start {
        return None;
    }
    let num: String = s[start..*pos].iter().collect();
    num.parse::<f64>().ok()
}

// ---------------------------------------------------------------------------
// Window Procedures
// ---------------------------------------------------------------------------

unsafe extern "system" fn main_wnd_proc(
    hwnd: ffi::HWND,
    msg: u32,
    wparam: ffi::WPARAM,
    lparam: ffi::LPARAM,
) -> ffi::LRESULT {
    match msg {
        ffi::WM_TIMER => {
            if wparam == TIMER_ANIM {
                APP.with(|cell| {
                    if let Some(state) = cell.borrow_mut().as_mut() {
                        state.tick();
                    }
                });
            }
            0
        }
        WM_APP_STATUS => {
            if let Some(s) = take_shared_status() {
                APP.with(|cell| {
                    if let Some(state) = cell.borrow_mut().as_mut() {
                        state.status_line = s;
                    }
                });
            }
            0
        }
        WM_APP_OUTCOME => {
            let payload = Box::from_raw(lparam as *mut OutcomePayload);
            APP.with(|cell| {
                if let Some(state) = cell.borrow_mut().as_mut() {
                    state.handle_outcome(*payload);
                }
            });
            0
        }
        WM_APP_DESKTOP_DONE => {
            let payload = Box::from_raw(lparam as *mut DesktopDonePayload);
            APP.with(|cell| {
                if let Some(state) = cell.borrow_mut().as_mut() {
                    state.handle_desktop_done(*payload);
                }
            });
            0
        }
        WM_APP_BG_UPDATE => {
            let payload = Box::from_raw(lparam as *mut BgUpdatePayload);
            APP.with(|cell| {
                if let Some(state) = cell.borrow_mut().as_mut() {
                    state.handle_bg_update(*payload);
                }
            });
            0
        }
        WM_APP_FX_CLICK => {
            let payload = Box::from_raw(lparam as *mut FxClickPayload);
            APP.with(|cell| {
                if let Some(state) = cell.borrow_mut().as_mut() {
                    state.fx = FxState {
                        active: true,
                        started: Instant::now(),
                        target: payload.target_rect,
                        start_x: payload.start_x,
                        start_y: payload.start_y,
                    };
                    ffi::SetWindowPos(
                        state.fx_hwnd,
                        ffi::HWND_TOPMOST,
                        0,
                        0,
                        state.screen_w,
                        state.screen_h,
                        ffi::SWP_NOACTIVATE | ffi::SWP_SHOWWINDOW,
                    );
                }
            });
            0
        }
        WM_APP_TRAY => {
            let event = (lparam as u32) & 0xFFFF;
            if event == ffi::WM_LBUTTONUP {
                APP.with(|cell| {
                    if let Some(state) = cell.borrow_mut().as_mut() {
                        if state.expanded {
                            state.collapse();
                        } else {
                            state.expand_and_focus();
                        }
                    }
                });
            } else if event == ffi::WM_RBUTTONUP {
                show_tray_menu(hwnd);
            }
            0
        }
        ffi::WM_COMMAND => {
            let id = wparam & 0xFFFF;
            match id {
                CMD_TRAY_OPEN => {
                    APP.with(|cell| {
                        if let Some(state) = cell.borrow_mut().as_mut() {
                            state.expand_and_focus();
                        }
                    });
                }
                CMD_TRAY_SETTINGS => {
                    APP.with(|cell| {
                        if let Some(state) = cell.borrow_mut().as_mut() {
                            state.open_settings();
                        }
                    });
                }
                CMD_TRAY_QUIT => {
                    ffi::PostQuitMessage(0);
                }
                _ => {}
            }
            0
        }
        ffi::WM_MOUSEMOVE => {
            let mx = ((lparam as i32) & 0xFFFF) as i16 as f32;
            let my = (((lparam as i32) >> 16) & 0xFFFF) as i16 as f32;
            APP.with(|cell| {
                if let Some(state) = cell.borrow_mut().as_mut() {
                    let was_pill = state.hover_pill;
                    state.hover_pill = true;
                    state.hover_send = state.expanded && state.rc_send.contains(mx, my);
                    state.hover_gear = state.expanded && state.rc_gear.contains(mx, my);
                    if !was_pill && !state.expanded {
                        state.update_targets();
                    }
                    let mut tme = ffi::TRACKMOUSEEVENT {
                        cb_size: size_of::<ffi::TRACKMOUSEEVENT>() as u32,
                        dw_flags: ffi::TME_LEAVE,
                        hwnd_track: hwnd,
                        dw_hover_time: 0,
                    };
                    ffi::TrackMouseEvent(&mut tme);
                }
            });
            0
        }
        ffi::WM_MOUSELEAVE => {
            APP.with(|cell| {
                if let Some(state) = cell.borrow_mut().as_mut() {
                    state.hover_pill = false;
                    state.hover_send = false;
                    state.hover_gear = false;
                    state.update_targets();
                }
            });
            0
        }
        ffi::WM_LBUTTONUP => {
            let mx = ((lparam as i32) & 0xFFFF) as i16 as f32;
            let my = (((lparam as i32) >> 16) & 0xFFFF) as i16 as f32;
            APP.with(|cell| {
                if let Some(state) = cell.borrow_mut().as_mut() {
                    if !state.expanded {
                        state.expand_and_focus();
                    } else if state.rc_gear.contains(mx, my) {
                        if state.settings_open {
                            state.close_settings();
                        } else {
                            state.open_settings();
                        }
                    } else if state.rc_send.contains(mx, my) {
                        state.submit_input();
                    } else {
                        ffi::SetFocus(hwnd);
                    }
                }
            });
            0
        }
        ffi::WM_CHAR => {
            let ch_u16 = wparam as u16;
            if let Some(ch) = char::from_u32(ch_u16 as u32) {
                APP.with(|cell| {
                    if let Some(state) = cell.borrow_mut().as_mut() {
                        if !state.expanded {
                            return;
                        }
                        match ch {
                            '\r' => state.submit_input(),
                            '\x08' => {
                                state.input.pop();
                            }
                            '\x1b' => {
                                if state.settings_open {
                                    state.close_settings();
                                } else {
                                    state.collapse();
                                }
                            }
                            '\x16' => {
                                // Ctrl+V paste
                                if let Some(p) = read_clipboard_text(hwnd) {
                                    state.input.push_str(&p.replace(['\r', '\n'], " "));
                                }
                            }
                            '\t' => {
                                if state.settings_open {
                                    state.close_settings();
                                } else {
                                    state.open_settings();
                                }
                            }
                            c if !c.is_control() => {
                                state.input.push(c);
                            }
                            _ => {}
                        }
                    }
                });
            }
            0
        }
        ffi::WM_KEYDOWN => {
            if wparam == ffi::VK_ESCAPE as usize {
                APP.with(|cell| {
                    if let Some(state) = cell.borrow_mut().as_mut() {
                        if state.settings_open {
                            state.close_settings();
                        } else {
                            state.collapse();
                        }
                    }
                });
            }
            0
        }
        ffi::WM_DESTROY => {
            ffi::PostQuitMessage(0);
            0
        }
        _ => ffi::DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: ffi::HWND,
    msg: u32,
    wparam: ffi::WPARAM,
    lparam: ffi::LPARAM,
) -> ffi::LRESULT {
    match msg {
        WM_APP_KEYTEST => {
            let payload = Box::from_raw(lparam as *mut KeyTestPayload);
            APP.with(|cell| {
                if let Some(state) = cell.borrow_mut().as_mut() {
                    state.draft.key_testing = false;
                    state.draft.key_test_result = payload.result;
                    state.render_settings();
                }
            });
            0
        }
        ffi::WM_LBUTTONUP => {
            let mx = ((lparam as i32) & 0xFFFF) as i16 as f32;
            let my = (((lparam as i32) >> 16) & 0xFFFF) as i16 as f32;
            let mut should_quit = false;
            APP.with(|cell| {
                if let Some(state) = cell.borrow_mut().as_mut() {
                    if state.draft.rc_close.contains(mx, my) {
                        state.close_settings();
                    } else if state.draft.rc_fg.contains(mx, my) {
                        state.draft.focus = SettingsField::ForegroundKey;
                    } else if state.draft.rc_bk.contains(mx, my) {
                        state.draft.focus = SettingsField::BackupKey;
                    } else if state.draft.rc_model.contains(mx, my) {
                        state.draft.focus = SettingsField::LiveModel;
                    } else if state.draft.rc_test.contains(mx, my) {
                        if !state.draft.key_testing {
                            state.draft.key_testing = true;
                            state.draft.key_test_result = "Testing key…".to_string();
                            let key = state.draft.foreground_key.clone();
                            let sh = hwnd as isize;
                            thread::spawn(move || {
                                let res = brain::test_key(&key);
                                let payload = Box::new(KeyTestPayload { result: res });
                                ffi::PostMessageW(
                                    sh as ffi::HWND,
                                    WM_APP_KEYTEST,
                                    0,
                                    Box::into_raw(payload) as ffi::LPARAM,
                                );
                            });
                        }
                    } else if state.draft.rc_voice.contains(mx, my) {
                        state.draft.voice = !state.draft.voice;
                    } else if state.draft.rc_thoughts.contains(mx, my) {
                        state.draft.thoughts = !state.draft.thoughts;
                    } else if state.draft.rc_confirm.contains(mx, my) {
                        state.draft.confirm_risky = !state.draft.confirm_risky;
                    } else if state.draft.rc_save.contains(mx, my) {
                        state.settings = Settings {
                            foreground_key: state.draft.foreground_key.trim().to_string(),
                            backup_key: state.draft.backup_key.trim().to_string(),
                            live_model: state.draft.live_model.trim().to_string(),
                            voice: state.draft.voice,
                            thoughts: state.draft.thoughts,
                            confirm_risky: state.draft.confirm_risky,
                        };
                        brain::save_settings(&state.settings);
                        state.status_line = "Settings saved".to_string();
                        state.close_settings();
                    } else if state.draft.rc_kill.contains(mx, my) {
                        should_quit = true;
                    }
                    if state.settings_open {
                        state.render_settings();
                    }
                }
            });
            if should_quit {
                ffi::PostQuitMessage(0);
            }
            0
        }
        ffi::WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam as u32) {
                APP.with(|cell| {
                    if let Some(state) = cell.borrow_mut().as_mut() {
                        match ch {
                            '\x1b' => state.close_settings(),
                            '\t' => {
                                state.draft.focus = match state.draft.focus {
                                    SettingsField::ForegroundKey => SettingsField::BackupKey,
                                    SettingsField::BackupKey => SettingsField::LiveModel,
                                    SettingsField::LiveModel => SettingsField::ForegroundKey,
                                };
                            }
                            '\x08' => {
                                state.draft.active_text_mut().pop();
                            }
                            '\x16' => {
                                if let Some(p) = read_clipboard_text(hwnd) {
                                    state
                                        .draft
                                        .active_text_mut()
                                        .push_str(&p.replace(['\r', '\n'], ""));
                                }
                            }
                            '\r' => {
                                state.settings = Settings {
                                    foreground_key: state.draft.foreground_key.trim().to_string(),
                                    backup_key: state.draft.backup_key.trim().to_string(),
                                    live_model: state.draft.live_model.trim().to_string(),
                                    voice: state.draft.voice,
                                    thoughts: state.draft.thoughts,
                                    confirm_risky: state.draft.confirm_risky,
                                };
                                brain::save_settings(&state.settings);
                                state.status_line = "Settings saved".to_string();
                                state.close_settings();
                            }
                            c if !c.is_control() => {
                                state.draft.active_text_mut().push(c);
                            }
                            _ => {}
                        }
                        if state.settings_open {
                            state.render_settings();
                        }
                    }
                });
            }
            0
        }
        ffi::WM_KEYDOWN => {
            if wparam == ffi::VK_ESCAPE as usize {
                APP.with(|cell| {
                    if let Some(state) = cell.borrow_mut().as_mut() {
                        state.close_settings();
                    }
                });
            }
            0
        }
        _ => ffi::DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn thought_wnd_proc(
    hwnd: ffi::HWND,
    msg: u32,
    wparam: ffi::WPARAM,
    lparam: ffi::LPARAM,
) -> ffi::LRESULT {
    ffi::DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn fx_wnd_proc(
    hwnd: ffi::HWND,
    msg: u32,
    wparam: ffi::WPARAM,
    lparam: ffi::LPARAM,
) -> ffi::LRESULT {
    ffi::DefWindowProcW(hwnd, msg, wparam, lparam)
}

// ---------------------------------------------------------------------------
// Drawing Helpers (Avatar, Vector Gear, Toggles, Fields)
// ---------------------------------------------------------------------------

fn draw_avatar(c: &mut LayeredCanvas, cx: f32, cy: f32, r: f32, orb: OrbState, t: f32) {
    match orb {
        OrbState::Idle => {
            // Soft amber breathing pulse orb.
            let pulse = 0.86 + 0.14 * (t * 2.2).sin();
            c.fill_circle(cx, cy, r * 1.95 * pulse, ACCENT.0, ACCENT.1, ACCENT.2, 26);
            c.fill_circle(cx, cy, r * 1.35 * pulse, ACCENT.0, ACCENT.1, ACCENT.2, 58);
            c.fill_circle(cx, cy, r, ACCENT.0, ACCENT.1, ACCENT.2, 255);
            c.fill_circle(
                cx - r * 0.25,
                cy - r * 0.25,
                r * 0.36,
                255,
                238,
                195,
                205,
            );
        }
        OrbState::Listening => {
            // Expanding concentric listening rings.
            let phase = (t * 1.8) % 1.0;
            let ring_r = r + phase * 9.0;
            let ring_a = ((1.0 - phase) * 190.0) as u8;
            c.stroke_circle(cx, cy, ring_r, 1.8, ACCENT_BRIGHT.0, ACCENT_BRIGHT.1, ACCENT_BRIGHT.2, ring_a);
            c.stroke_circle(
                cx,
                cy,
                r + 2.8 + 1.0 * (t * 5.0).sin(),
                1.3,
                ACCENT.0,
                ACCENT.1,
                ACCENT.2,
                160,
            );
            c.fill_circle(cx, cy, r * 0.85, ACCENT_BRIGHT.0, ACCENT_BRIGHT.1, ACCENT_BRIGHT.2, 255);
        }
        OrbState::Working => {
            // Smooth amber spinner arc around orb core.
            let angle = t * 5.2;
            c.stroke_circle(cx, cy, r + 3.2, 1.8, 255, 255, 255, 28);
            c.stroke_arc(
                cx,
                cy,
                r + 3.2,
                angle,
                angle + 2.15,
                2.0,
                ACCENT_BRIGHT.0,
                ACCENT_BRIGHT.1,
                ACCENT_BRIGHT.2,
                250,
            );
            c.fill_circle(cx, cy, r * 0.62, ACCENT.0, ACCENT.1, ACCENT.2, 235);
        }
    }
}

fn draw_vector_gear(c: &mut LayeredCanvas, cx: f32, cy: f32, r: f32, col: (u8, u8, u8), a: u8) {
    let teeth = 8;
    for i in 0..teeth {
        let ang = (i as f32) * std::f32::consts::TAU / (teeth as f32);
        let x1 = cx + ang.cos() * (r * 0.78);
        let y1 = cy + ang.sin() * (r * 0.78);
        let x2 = cx + ang.cos() * (r * 1.18);
        let y2 = cy + ang.sin() * (r * 1.18);
        c.draw_line(x1, y1, x2, y2, 2.2, col.0, col.1, col.2, a);
    }
    c.stroke_circle(cx, cy, r * 0.72, 1.7, col.0, col.1, col.2, a);
    c.stroke_circle(cx, cy, r * 0.28, 1.2, col.0, col.1, col.2, (a as u16 * 150 / 255) as u8);
}

fn draw_close_x(c: &mut LayeredCanvas, cx: f32, cy: f32, r: f32, col: (u8, u8, u8), a: u8) {
    c.draw_line(cx - r, cy - r, cx + r, cy + r, 1.6, col.0, col.1, col.2, a);
    c.draw_line(cx + r, cy - r, cx - r, cy + r, 1.6, col.0, col.1, col.2, a);
}

fn draw_settings_field(
    c: &mut LayeredCanvas,
    te: &mut TextEngine,
    rect: RectF,
    text: &str,
    placeholder: &str,
    focused: bool,
    caret_on: bool,
) {
    let bg = if focused { FIELD_BG_FOCUS } else { FIELD_BG };
    c.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 9.0, bg.0, bg.1, bg.2, 255);
    let brd = if focused { ACCENT } else { (255, 255, 255) };
    let brd_a = if focused { 145 } else { 24 };
    c.stroke_rounded_rect(
        rect.x, rect.y, rect.w, rect.h, 9.0, 1.0, brd.0, brd.1, brd.2, brd_a,
    );

    let tx = (rect.x + 11.0) as i32;
    let tw = (rect.w - 22.0) as i32;
    if text.is_empty() {
        te.draw(
            c,
            placeholder,
            tx,
            rect.y as i32,
            tw,
            rect.h as i32,
            12,
            400,
            TEXT_MUTED,
            240,
            ffi::DT_LEFT | ffi::DT_VCENTER | ffi::DT_SINGLELINE,
        );
        if focused && caret_on {
            c.fill_rounded_rect(
                tx as f32,
                rect.y + 9.0,
                1.5,
                rect.h - 18.0,
                0.7,
                ACCENT.0,
                ACCENT.1,
                ACCENT.2,
                255,
            );
        }
    } else {
        let vis = tail_to_fit(te, text, tw - 4, 12, 400);
        te.draw(
            c,
            &vis,
            tx,
            rect.y as i32,
            tw,
            rect.h as i32,
            12,
            400,
            TEXT_PRIMARY,
            255,
            ffi::DT_LEFT | ffi::DT_VCENTER | ffi::DT_SINGLELINE,
        );
        if focused && caret_on {
            let mw = te.measure_width(&vis, 12, 400);
            let cx = (tx + mw + 2).min(tx + tw);
            c.fill_rounded_rect(
                cx as f32,
                rect.y + 9.0,
                1.5,
                rect.h - 18.0,
                0.7,
                ACCENT.0,
                ACCENT.1,
                ACCENT.2,
                255,
            );
        }
    }
}

fn draw_toggle_row(
    c: &mut LayeredCanvas,
    te: &mut TextEngine,
    rect: RectF,
    title: &str,
    sub: &str,
    progress: f32,
) {
    te.draw(
        c,
        title,
        rect.x as i32,
        (rect.y + 1.0) as i32,
        (rect.w - 60.0) as i32,
        16,
        13,
        500,
        TEXT_PRIMARY,
        255,
        ffi::DT_LEFT | ffi::DT_VCENTER | ffi::DT_SINGLELINE,
    );
    te.draw(
        c,
        sub,
        rect.x as i32,
        (rect.y + 18.0) as i32,
        (rect.w - 60.0) as i32,
        14,
        11,
        400,
        TEXT_MUTED,
        235,
        ffi::DT_LEFT | ffi::DT_VCENTER | ffi::DT_SINGLELINE,
    );

    // iOS pill toggle track.
    let tw = 40.0;
    let th = 22.0;
    let tx = rect.x + rect.w - tw;
    let ty = rect.y + (rect.h - th) * 0.5;
    let r = lerp_u8(46, ACCENT.0, progress);
    let g = lerp_u8(46, ACCENT.1, progress);
    let b = lerp_u8(54, ACCENT.2, progress);
    c.fill_rounded_rect(tx, ty, tw, th, th * 0.5, r, g, b, 255);
    c.stroke_rounded_rect(tx, ty, tw, th, th * 0.5, 1.0, 255, 255, 255, 28);

    // Animated knob.
    let knob_r = 8.0;
    let kx = tx + 11.0 + progress * (tw - 22.0);
    let ky = ty + th * 0.5;
    c.fill_circle(kx, ky + 0.8, knob_r + 0.5, 0, 0, 0, 55);
    c.fill_circle(kx, ky, knob_r, 250, 250, 252, 255);
}

// ---------------------------------------------------------------------------
// Software 32-bit Premultiplied ARGB Canvas + UpdateLayeredWindow
// ---------------------------------------------------------------------------

struct LayeredCanvas {
    max_w: usize,
    max_h: usize,
    w: usize,
    h: usize,
    hdc: ffi::HDC,
    hbmp: ffi::HBITMAP,
    old_obj: ffi::HGDIOBJ,
    bits: *mut u32,
}

impl LayeredCanvas {
    fn new(max_w: usize, max_h: usize) -> Self {
        let mw = max_w.max(1);
        let mh = max_h.max(1);
        let screen_dc = unsafe { ffi::GetDC(null_mut()) };
        let hdc = unsafe { ffi::CreateCompatibleDC(screen_dc) };
        unsafe { ffi::ReleaseDC(null_mut(), screen_dc) };

        let bmi = ffi::BITMAPINFO {
            bmi_header: ffi::BITMAPINFOHEADER {
                bi_size: size_of::<ffi::BITMAPINFOHEADER>() as u32,
                bi_width: mw as i32,
                bi_height: -(mh as i32), // top-down DIB
                bi_planes: 1,
                bi_bit_count: 32,
                bi_compression: ffi::BI_RGB,
                bi_size_image: 0,
                bi_x_pels_per_meter: 0,
                bi_y_pels_per_meter: 0,
                bi_clr_used: 0,
                bi_clr_important: 0,
            },
            bmi_colors: [ffi::RGBQUAD {
                rgb_blue: 0,
                rgb_green: 0,
                rgb_red: 0,
                rgb_reserved: 0,
            }],
        };

        let mut raw_bits: *mut c_void = null_mut();
        let hbmp = unsafe {
            ffi::CreateDIBSection(hdc, &bmi, ffi::DIB_RGB_COLORS, &mut raw_bits, null_mut(), 0)
        };
        let old_obj = unsafe { ffi::SelectObject(hdc, hbmp) };

        Self {
            max_w: mw,
            max_h: mh,
            w: mw,
            h: mh,
            hdc,
            hbmp,
            old_obj,
            bits: raw_bits as *mut u32,
        }
    }

    fn resize_view(&mut self, w: usize, h: usize) {
        self.w = w.clamp(1, self.max_w);
        self.h = h.clamp(1, self.max_h);
    }

    fn clear(&mut self) {
        if self.bits.is_null() {
            return;
        }
        unsafe {
            for y in 0..self.h {
                let row = self.bits.add(y * self.max_w);
                std::ptr::write_bytes(row, 0, self.w);
            }
        }
    }

    #[inline]
    fn blend_px(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8) {
        if a == 0 || x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 || self.bits.is_null()
        {
            return;
        }
        let idx = (y as usize) * self.max_w + (x as usize);
        let sa = a as u32;
        let sr = (r as u32 * sa + 127) / 255;
        let sg = (g as u32 * sa + 127) / 255;
        let sb = (b as u32 * sa + 127) / 255;

        unsafe {
            let dst = *self.bits.add(idx);
            if sa == 255 {
                *self.bits.add(idx) = (255 << 24) | (sr << 16) | (sg << 8) | sb;
                return;
            }
            let da = (dst >> 24) & 0xFF;
            let dr = (dst >> 16) & 0xFF;
            let dg = (dst >> 8) & 0xFF;
            let db = dst & 0xFF;
            let inv = 255 - sa;
            let oa = (sa + (da * inv + 127) / 255).min(255);
            let or = (sr + (dr * inv + 127) / 255).min(255);
            let og = (sg + (dg * inv + 127) / 255).min(255);
            let ob = (sb + (db * inv + 127) / 255).min(255);
            *self.bits.add(idx) = (oa << 24) | (or << 16) | (og << 8) | ob;
        }
    }

    fn fill_rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, cr: u8, cg: u8, cb: u8, ca: u8) {
        let min_x = (x.floor() as i32 - 1).max(0);
        let min_y = (y.floor() as i32 - 1).max(0);
        let max_x = ((x + w).ceil() as i32 + 1).min(self.w as i32 - 1);
        let max_y = ((y + h).ceil() as i32 + 1).min(self.h as i32 - 1);
        let rr = r.min(w * 0.5).min(h * 0.5).max(0.0);
        let cx = x + w * 0.5;
        let cy = y + h * 0.5;
        let hx = w * 0.5 - rr;
        let hy = h * 0.5 - rr;

        for py in min_y..=max_y {
            let fy = py as f32 + 0.5;
            let dy = ((fy - cy).abs() - hy).max(0.0);
            for px in min_x..=max_x {
                let fx = px as f32 + 0.5;
                let dx = ((fx - cx).abs() - hx).max(0.0);
                let dist = (dx * dx + dy * dy).sqrt() - rr;
                if dist <= 0.6 {
                    let cov = (0.6 - dist).clamp(0.0, 1.0);
                    let a = ((ca as f32) * cov) as u8;
                    self.blend_px(px, py, cr, cg, cb, a);
                }
            }
        }
    }

    fn fill_rounded_rect_gradient(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        top: (u8, u8, u8),
        bot: (u8, u8, u8),
        ca: u8,
    ) {
        let min_x = (x.floor() as i32 - 1).max(0);
        let min_y = (y.floor() as i32 - 1).max(0);
        let max_x = ((x + w).ceil() as i32 + 1).min(self.w as i32 - 1);
        let max_y = ((y + h).ceil() as i32 + 1).min(self.h as i32 - 1);
        let rr = r.min(w * 0.5).min(h * 0.5).max(0.0);
        let cx = x + w * 0.5;
        let cy = y + h * 0.5;
        let hx = w * 0.5 - rr;
        let hy = h * 0.5 - rr;

        for py in min_y..=max_y {
            let fy = py as f32 + 0.5;
            let t = ((fy - y) / h.max(1.0)).clamp(0.0, 1.0);
            let cr = lerp_u8(top.0, bot.0, t);
            let cg = lerp_u8(top.1, bot.1, t);
            let cb = lerp_u8(top.2, bot.2, t);
            let dy = ((fy - cy).abs() - hy).max(0.0);
            for px in min_x..=max_x {
                let fx = px as f32 + 0.5;
                let dx = ((fx - cx).abs() - hx).max(0.0);
                let dist = (dx * dx + dy * dy).sqrt() - rr;
                if dist <= 0.6 {
                    let cov = (0.6 - dist).clamp(0.0, 1.0);
                    self.blend_px(px, py, cr, cg, cb, ((ca as f32) * cov) as u8);
                }
            }
        }
    }

    fn stroke_rounded_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        stroke: f32,
        cr: u8,
        cg: u8,
        cb: u8,
        ca: u8,
    ) {
        let min_x = (x.floor() as i32 - 2).max(0);
        let min_y = (y.floor() as i32 - 2).max(0);
        let max_x = ((x + w).ceil() as i32 + 2).min(self.w as i32 - 1);
        let max_y = ((y + h).ceil() as i32 + 2).min(self.h as i32 - 1);
        let rr = r.min(w * 0.5).min(h * 0.5).max(0.0);
        let cx = x + w * 0.5;
        let cy = y + h * 0.5;
        let hx = w * 0.5 - rr;
        let hy = h * 0.5 - rr;
        let hs = stroke * 0.5;

        for py in min_y..=max_y {
            let fy = py as f32 + 0.5;
            let dy = ((fy - cy).abs() - hy).max(0.0);
            for px in min_x..=max_x {
                let fx = px as f32 + 0.5;
                let dx = ((fx - cx).abs() - hx).max(0.0);
                let d = (dx * dx + dy * dy).sqrt() - rr;
                let ring = (d.abs() - hs).max(0.0);
                if ring < 1.0 {
                    let cov = (1.0 - ring).clamp(0.0, 1.0);
                    self.blend_px(px, py, cr, cg, cb, ((ca as f32) * cov) as u8);
                }
            }
        }
    }

    // Flush-top camera-bump notch (square top edge, smooth rounded bottom corners).
    fn fill_notch(&mut self, x: f32, y: f32, w: f32, h: f32, r_bot: f32, cr: u8, cg: u8, cb: u8, ca: u8) {
        self.fill_notch_gradient(x, y, w, h, r_bot, (cr, cg, cb), (cr, cg, cb), ca);
    }

    fn fill_notch_gradient(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r_bot: f32,
        top: (u8, u8, u8),
        bot: (u8, u8, u8),
        ca: u8,
    ) {
        let min_x = (x.floor() as i32 - 1).max(0);
        let min_y = (y.floor() as i32).max(0);
        let max_x = ((x + w).ceil() as i32 + 1).min(self.w as i32 - 1);
        let max_y = ((y + h).ceil() as i32 + 1).min(self.h as i32 - 1);
        let rr = r_bot.min(w * 0.5).min(h).max(0.0);
        let cx = x + w * 0.5;
        let hx = w * 0.5 - rr;
        let by = y + h - rr;

        for py in min_y..=max_y {
            let fy = py as f32 + 0.5;
            let t = ((fy - y) / h.max(1.0)).clamp(0.0, 1.0);
            let cr = lerp_u8(top.0, bot.0, t);
            let cg = lerp_u8(top.1, bot.1, t);
            let cb = lerp_u8(top.2, bot.2, t);
            for px in min_x..=max_x {
                let fx = px as f32 + 0.5;
                let dist = if fy < by {
                    (fx - cx).abs() - w * 0.5
                } else {
                    let dx = ((fx - cx).abs() - hx).max(0.0);
                    let dy = fy - by;
                    (dx * dx + dy * dy).sqrt() - rr
                };
                if dist <= 0.6 {
                    let cov = (0.6 - dist).clamp(0.0, 1.0);
                    self.blend_px(px, py, cr, cg, cb, ((ca as f32) * cov) as u8);
                }
            }
        }
    }

    fn stroke_notch(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r_bot: f32,
        stroke: f32,
        cr: u8,
        cg: u8,
        cb: u8,
        ca: u8,
    ) {
        let min_x = (x.floor() as i32 - 2).max(0);
        let min_y = (y.floor() as i32).max(0);
        let max_x = ((x + w).ceil() as i32 + 2).min(self.w as i32 - 1);
        let max_y = ((y + h).ceil() as i32 + 2).min(self.h as i32 - 1);
        let rr = r_bot.min(w * 0.5).min(h).max(0.0);
        let cx = x + w * 0.5;
        let hx = w * 0.5 - rr;
        let by = y + h - rr;
        let hs = stroke * 0.5;

        for py in min_y..=max_y {
            let fy = py as f32 + 0.5;
            for px in min_x..=max_x {
                let fx = px as f32 + 0.5;
                let dist = if fy < by {
                    (fx - cx).abs() - w * 0.5
                } else {
                    let dx = ((fx - cx).abs() - hx).max(0.0);
                    let dy = fy - by;
                    (dx * dx + dy * dy).sqrt() - rr
                };
                let ring = (dist.abs() - hs).max(0.0);
                if ring < 1.0 {
                    let cov = (1.0 - ring).clamp(0.0, 1.0);
                    self.blend_px(px, py, cr, cg, cb, ((ca as f32) * cov) as u8);
                }
            }
        }
    }

    fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, cr: u8, cg: u8, cb: u8, ca: u8) {
        let min_x = ((cx - r - 1.5).floor() as i32).max(0);
        let min_y = ((cy - r - 1.5).floor() as i32).max(0);
        let max_x = ((cx + r + 1.5).ceil() as i32).min(self.w as i32 - 1);
        let max_y = ((cy + r + 1.5).ceil() as i32).min(self.h as i32 - 1);
        for py in min_y..=max_y {
            let dy = py as f32 + 0.5 - cy;
            for px in min_x..=max_x {
                let dx = px as f32 + 0.5 - cx;
                let d = (dx * dx + dy * dy).sqrt() - r;
                if d <= 0.7 {
                    let cov = (0.7 - d).clamp(0.0, 1.0);
                    self.blend_px(px, py, cr, cg, cb, ((ca as f32) * cov) as u8);
                }
            }
        }
    }

    fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, stroke: f32, cr: u8, cg: u8, cb: u8, ca: u8) {
        let hs = stroke * 0.5;
        let min_x = ((cx - r - hs - 1.5).floor() as i32).max(0);
        let min_y = ((cy - r - hs - 1.5).floor() as i32).max(0);
        let max_x = ((cx + r + hs + 1.5).ceil() as i32).min(self.w as i32 - 1);
        let max_y = ((cy + r + hs + 1.5).ceil() as i32).min(self.h as i32 - 1);
        for py in min_y..=max_y {
            let dy = py as f32 + 0.5 - cy;
            for px in min_x..=max_x {
                let dx = px as f32 + 0.5 - cx;
                let ring = (((dx * dx + dy * dy).sqrt() - r).abs() - hs).max(0.0);
                if ring < 1.0 {
                    self.blend_px(px, py, cr, cg, cb, ((ca as f32) * (1.0 - ring)) as u8);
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
        stroke: f32,
        cr: u8,
        cg: u8,
        cb: u8,
        ca: u8,
    ) {
        let hs = stroke * 0.5;
        let tau = std::f32::consts::TAU;
        let span = (end_rad - start_rad).rem_euclid(tau);
        let min_x = ((cx - r - hs - 1.5).floor() as i32).max(0);
        let min_y = ((cy - r - hs - 1.5).floor() as i32).max(0);
        let max_x = ((cx + r + hs + 1.5).ceil() as i32).min(self.w as i32 - 1);
        let max_y = ((cy + r + hs + 1.5).ceil() as i32).min(self.h as i32 - 1);

        for py in min_y..=max_y {
            let dy = py as f32 + 0.5 - cy;
            for px in min_x..=max_x {
                let dx = px as f32 + 0.5 - cx;
                let d = (dx * dx + dy * dy).sqrt();
                let ring = ((d - r).abs() - hs).max(0.0);
                if ring < 1.0 {
                    let ang = dy.atan2(dx);
                    let rel = (ang - start_rad).rem_euclid(tau);
                    if rel <= span {
                        let cov = (1.0 - ring).clamp(0.0, 1.0);
                        self.blend_px(px, py, cr, cg, cb, ((ca as f32) * cov) as u8);
                    }
                }
            }
        }
    }

    fn draw_line(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        thickness: f32,
        cr: u8,
        cg: u8,
        cb: u8,
        ca: u8,
    ) {
        let ht = thickness * 0.5;
        let min_x = (x0.min(x1) - ht - 1.5).floor() as i32;
        let max_x = (x0.max(x1) + ht + 1.5).ceil() as i32;
        let min_y = (y0.min(y1) - ht - 1.5).floor() as i32;
        let max_y = (y0.max(y1) + ht + 1.5).ceil() as i32;
        let vx = x1 - x0;
        let vy = y1 - y0;
        let len_sq = vx * vx + vy * vy;

        for py in min_y.max(0)..=max_y.min(self.h as i32 - 1) {
            for px in min_x.max(0)..=max_x.min(self.w as i32 - 1) {
                let fx = px as f32 + 0.5;
                let fy = py as f32 + 0.5;
                let t = if len_sq > 1e-4 {
                    (((fx - x0) * vx + (fy - y0) * vy) / len_sq).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let cx = x0 + t * vx;
                let cy = y0 + t * vy;
                let d = ((fx - cx) * (fx - cx) + (fy - cy) * (fy - cy)).sqrt();
                let dist = (d - ht).max(0.0);
                if dist < 1.0 {
                    self.blend_px(px, py, cr, cg, cb, ((ca as f32) * (1.0 - dist)) as u8);
                }
            }
        }
    }

    fn draw_hline_fade(&mut self, x0: f32, x1: f32, y: f32, cr: u8, cg: u8, cb: u8, ca: u8) {
        let py = y.round() as i32;
        let span = (x1 - x0).max(1.0);
        for px in (x0 as i32).max(0)..=(x1 as i32).min(self.w as i32 - 1) {
            let t = ((px as f32 - x0) / span).clamp(0.0, 1.0);
            let fade = (t * std::f32::consts::PI).sin();
            self.blend_px(px, py, cr, cg, cb, ((ca as f32) * fade) as u8);
        }
    }

    fn present(&self, hwnd: ffi::HWND, win_x: i32, win_y: i32) {
        let screen_dc = unsafe { ffi::GetDC(null_mut()) };
        let mut pt_dst = ffi::POINT { x: win_x, y: win_y };
        let mut sz = ffi::SIZE {
            cx: self.w as i32,
            cy: self.h as i32,
        };
        let mut pt_src = ffi::POINT { x: 0, y: 0 };
        let mut blend = ffi::BLENDFUNCTION {
            blend_op: ffi::AC_SRC_OVER,
            blend_flags: 0,
            source_constant_alpha: 255,
            alpha_format: ffi::AC_SRC_ALPHA,
        };
        unsafe {
            ffi::UpdateLayeredWindow(
                hwnd,
                screen_dc,
                &mut pt_dst,
                &mut sz,
                self.hdc,
                &mut pt_src,
                0,
                &mut blend,
                ffi::ULW_ALPHA,
            );
            ffi::ReleaseDC(null_mut(), screen_dc);
        }
    }
}

impl Drop for LayeredCanvas {
    fn drop(&mut self) {
        unsafe {
            if !self.hdc.is_null() {
                if !self.old_obj.is_null() {
                    ffi::SelectObject(self.hdc, self.old_obj);
                }
                if !self.hbmp.is_null() {
                    ffi::DeleteObject(self.hbmp);
                }
                ffi::DeleteDC(self.hdc);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Alpha-Preserving Anti-Aliased Text Rasterizer (via GDI ANTIALIASED_QUALITY)
// ---------------------------------------------------------------------------

struct TextEngine {
    hdc: ffi::HDC,
    hbmp: ffi::HBITMAP,
    old_obj: ffi::HGDIOBJ,
    bits: *mut u32,
    w: usize,
    h: usize,
}

impl TextEngine {
    fn new() -> Self {
        let w = 520usize;
        let h = 240usize;
        let screen_dc = unsafe { ffi::GetDC(null_mut()) };
        let hdc = unsafe { ffi::CreateCompatibleDC(screen_dc) };
        unsafe { ffi::ReleaseDC(null_mut(), screen_dc) };

        let bmi = ffi::BITMAPINFO {
            bmi_header: ffi::BITMAPINFOHEADER {
                bi_size: size_of::<ffi::BITMAPINFOHEADER>() as u32,
                bi_width: w as i32,
                bi_height: -(h as i32),
                bi_planes: 1,
                bi_bit_count: 32,
                bi_compression: ffi::BI_RGB,
                bi_size_image: 0,
                bi_x_pels_per_meter: 0,
                bi_y_pels_per_meter: 0,
                bi_clr_used: 0,
                bi_clr_important: 0,
            },
            bmi_colors: [ffi::RGBQUAD {
                rgb_blue: 0,
                rgb_green: 0,
                rgb_red: 0,
                rgb_reserved: 0,
            }],
        };

        let mut raw_bits: *mut c_void = null_mut();
        let hbmp = unsafe {
            ffi::CreateDIBSection(hdc, &bmi, ffi::DIB_RGB_COLORS, &mut raw_bits, null_mut(), 0)
        };
        let old_obj = unsafe { ffi::SelectObject(hdc, hbmp) };
        unsafe {
            ffi::SetBkMode(hdc, ffi::TRANSPARENT);
            ffi::SetTextColor(hdc, 0x00FF_FFFF);
        }

        Self {
            hdc,
            hbmp,
            old_obj,
            bits: raw_bits as *mut u32,
            w,
            h,
        }
    }

    fn make_font(&self, px_size: i32, weight: i32) -> ffi::HFONT {
        let face = wide("Segoe UI");
        unsafe {
            ffi::CreateFontW(
                -px_size,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                ffi::DEFAULT_CHARSET,
                ffi::OUT_DEFAULT_PRECIS,
                ffi::CLIP_DEFAULT_PRECIS,
                ffi::ANTIALIASED_QUALITY,
                ffi::DEFAULT_PITCH | ffi::FF_SWISS,
                face.as_ptr(),
            )
        }
    }

    fn draw(
        &mut self,
        canvas: &mut LayeredCanvas,
        text: &str,
        dst_x: i32,
        dst_y: i32,
        box_w: i32,
        box_h: i32,
        px_size: i32,
        weight: i32,
        color: (u8, u8, u8),
        alpha: u8,
        flags: u32,
    ) {
        if text.is_empty() || box_w <= 0 || box_h <= 0 || alpha == 0 || self.bits.is_null() {
            return;
        }
        let rw = (box_w as usize).min(self.w);
        let rh = (box_h as usize).min(self.h);

        // Clear scratch region to black.
        unsafe {
            for y in 0..rh {
                std::ptr::write_bytes(self.bits.add(y * self.w), 0, rw);
            }
        }

        let font = self.make_font(px_size, weight);
        let old_font = unsafe { ffi::SelectObject(self.hdc, font) };
        let wtext = wide(text);
        let mut rect = ffi::RECT {
            left: 0,
            top: 0,
            right: rw as i32,
            bottom: rh as i32,
        };
        unsafe {
            ffi::SetTextColor(self.hdc, 0x00FF_FFFF);
            ffi::DrawTextW(
                self.hdc,
                wtext.as_ptr(),
                (wtext.len().saturating_sub(1)) as i32,
                &mut rect,
                flags | ffi::DT_NOPREFIX,
            );
            ffi::SelectObject(self.hdc, old_font);
            ffi::DeleteObject(font);
        }

        // Composite luminance coverage onto target premultiplied ARGB canvas.
        for y in 0..rh {
            let row = unsafe { self.bits.add(y * self.w) };
            for x in 0..rw {
                let px = unsafe { *row.add(x) };
                if (px & 0x00FF_FFFF) == 0 {
                    continue;
                }
                let r = (px >> 16) & 0xFF;
                let g = (px >> 8) & 0xFF;
                let b = px & 0xFF;
                let cov = ((r + g + b) / 3).min(255);
                let eff_a = ((cov * alpha as u32) / 255) as u8;
                if eff_a > 0 {
                    canvas.blend_px(
                        dst_x + x as i32,
                        dst_y + y as i32,
                        color.0,
                        color.1,
                        color.2,
                        eff_a,
                    );
                }
            }
        }
    }

    fn measure_width(&mut self, text: &str, px_size: i32, weight: i32) -> i32 {
        if text.is_empty() {
            return 0;
        }
        let font = self.make_font(px_size, weight);
        let old_font = unsafe { ffi::SelectObject(self.hdc, font) };
        let wtext = wide(text);
        let mut sz = ffi::SIZE { cx: 0, cy: 0 };
        unsafe {
            ffi::GetTextExtentPoint32W(
                self.hdc,
                wtext.as_ptr(),
                (wtext.len().saturating_sub(1)) as i32,
                &mut sz,
            );
            ffi::SelectObject(self.hdc, old_font);
            ffi::DeleteObject(font);
        }
        sz.cx
    }

    fn wrap_lines(&mut self, text: &str, max_w: i32, px_size: i32, weight: i32) -> Vec<String> {
        let mut lines = Vec::new();
        for para in text.lines() {
            if para.trim().is_empty() {
                lines.push(String::new());
                continue;
            }
            let mut cur = String::new();
            for word in para.split_whitespace() {
                let candidate = if cur.is_empty() {
                    word.to_string()
                } else {
                    format!("{} {}", cur, word)
                };
                if self.measure_width(&candidate, px_size, weight) <= max_w || cur.is_empty() {
                    cur = candidate;
                } else {
                    lines.push(cur);
                    cur = word.to_string();
                }
            }
            if !cur.is_empty() {
                lines.push(cur);
            }
        }
        lines
    }
}

impl Drop for TextEngine {
    fn drop(&mut self) {
        unsafe {
            if !self.hdc.is_null() {
                if !self.old_obj.is_null() {
                    ffi::SelectObject(self.hdc, self.old_obj);
                }
                if !self.hbmp.is_null() {
                    ffi::DeleteObject(self.hbmp);
                }
                ffi::DeleteDC(self.hdc);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Tray Icon & Menu Helpers
// ---------------------------------------------------------------------------

fn create_amber_orb_icon() -> ffi::HICON {
    let size = 16usize;
    let mut pixels = vec![0u32; size * size];
    let c = (size as f32) * 0.5;
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 + 0.5 - c;
            let dy = y as f32 + 0.5 - c;
            let d = (dx * dx + dy * dy).sqrt();
            if d <= 6.8 {
                let a = ((6.8 - d).clamp(0.0, 1.0) * 255.0) as u32;
                let glow = ((1.0 - d / 6.8).clamp(0.0, 1.0) * 40.0) as u32;
                let r = (ACCENT.0 as u32 + glow).min(255);
                let g = (ACCENT.1 as u32 + glow).min(255);
                let b = (ACCENT.2 as u32).min(255);
                pixels[y * size + x] = (a << 24) | (r << 16) | (g << 8) | b;
            }
        }
    }
    let mask_bytes = vec![0u8; size * 4];
    unsafe {
        let hbm_color = ffi::CreateBitmap(size as i32, size as i32, 1, 32, pixels.as_ptr() as *const c_void);
        let hbm_mask = ffi::CreateBitmap(size as i32, size as i32, 1, 1, mask_bytes.as_ptr() as *const c_void);
        let info = ffi::ICONINFO {
            f_icon: 1,
            x_hotspot: 0,
            y_hotspot: 0,
            hbm_mask,
            hbm_color,
        };
        let icon = ffi::CreateIconIndirect(&info);
        ffi::DeleteObject(hbm_color);
        ffi::DeleteObject(hbm_mask);
        icon
    }
}

fn add_tray_icon(hwnd: ffi::HWND, icon: ffi::HICON) {
    let mut nid: ffi::NOTIFYICONDATAW = unsafe { zeroed() };
    nid.cb_size = size_of::<ffi::NOTIFYICONDATAW>() as u32;
    nid.hwnd = hwnd;
    nid.u_id = TRAY_ID;
    nid.u_flags = ffi::NIF_MESSAGE | ffi::NIF_ICON | ffi::NIF_TIP;
    nid.u_callback_message = WM_APP_TRAY;
    nid.h_icon = icon;
    let tip = wide("Raven");
    for (i, &c) in tip.iter().take(nid.sz_tip.len() - 1).enumerate() {
        nid.sz_tip[i] = c;
    }
    unsafe {
        ffi::Shell_NotifyIconW(ffi::NIM_ADD, &nid);
    }
}

fn remove_tray_icon(hwnd: ffi::HWND) {
    let mut nid: ffi::NOTIFYICONDATAW = unsafe { zeroed() };
    nid.cb_size = size_of::<ffi::NOTIFYICONDATAW>() as u32;
    nid.hwnd = hwnd;
    nid.u_id = TRAY_ID;
    unsafe {
        ffi::Shell_NotifyIconW(ffi::NIM_DELETE, &nid);
    }
}

unsafe fn show_tray_menu(hwnd: ffi::HWND) {
    let menu = ffi::CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    ffi::AppendMenuW(menu, ffi::MF_STRING, CMD_TRAY_OPEN, wide("Open Raven").as_ptr());
    ffi::AppendMenuW(menu, ffi::MF_STRING, CMD_TRAY_SETTINGS, wide("Settings").as_ptr());
    ffi::AppendMenuW(menu, ffi::MF_SEPARATOR, 0, null());
    ffi::AppendMenuW(menu, ffi::MF_STRING, CMD_TRAY_QUIT, wide("Quit").as_ptr());

    let mut pt = ffi::POINT { x: 0, y: 0 };
    ffi::GetCursorPos(&mut pt);
    ffi::SetForegroundWindow(hwnd);
    ffi::TrackPopupMenu(
        menu,
        ffi::TPM_RIGHTBUTTON | ffi::TPM_BOTTOMALIGN,
        pt.x,
        pt.y,
        0,
        hwnd,
        null(),
    );
    ffi::DestroyMenu(menu);
}

// ---------------------------------------------------------------------------
// Utility Functions
// ---------------------------------------------------------------------------

fn register_class(
    h_instance: ffi::HINSTANCE,
    name: &str,
    proc_fn: unsafe extern "system" fn(ffi::HWND, u32, ffi::WPARAM, ffi::LPARAM) -> ffi::LRESULT,
) {
    let cname = wide(name);
    let wc = ffi::WNDCLASSEXW {
        cb_size: size_of::<ffi::WNDCLASSEXW>() as u32,
        style: 0,
        lpfn_wnd_proc: Some(proc_fn),
        cb_cls_extra: 0,
        cb_wnd_extra: 0,
        h_instance,
        h_icon: null_mut(),
        h_cursor: unsafe { ffi::LoadCursorW(null_mut(), ffi::IDC_ARROW) },
        h_br_background: null_mut(),
        lpsz_menu_name: null(),
        lpsz_class_name: cname.as_ptr(),
        h_icon_sm: null_mut(),
    };
    unsafe {
        ffi::RegisterClassExW(&wc);
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn read_clipboard_text(hwnd: ffi::HWND) -> Option<String> {
    unsafe {
        if ffi::OpenClipboard(hwnd) == 0 {
            return None;
        }
        let handle = ffi::GetClipboardData(ffi::CF_UNICODETEXT);
        let result = if !handle.is_null() {
            let ptr = ffi::GlobalLock(handle) as *const u16;
            if !ptr.is_null() {
                let mut len = 0;
                while *ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                let text = String::from_utf16_lossy(slice);
                ffi::GlobalUnlock(handle);
                Some(text)
            } else {
                None
            }
        } else {
            None
        };
        ffi::CloseClipboard();
        result
    }
}

fn mask_key(key: &str) -> String {
    let n = key.chars().count();
    if n == 0 {
        return String::new();
    }
    if n <= 8 {
        return "•".repeat(n);
    }
    let tail: String = key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    let head: String = key.chars().take(4).collect();
    format!("{}{}{}", head, "•".repeat((n - 8).min(14)), tail)
}

fn tail_to_fit(te: &mut TextEngine, text: &str, max_w: i32, px: i32, weight: i32) -> String {
    if te.measure_width(text, px, weight) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut start = 0;
    while start < chars.len() {
        let sub: String = chars[start..].iter().collect();
        if te.measure_width(&sub, px, weight) <= max_w {
            return sub;
        }
        start += 1;
    }
    String::new()
}

fn truncate_single_line(s: &str, max_chars: usize) -> String {
    let flat: String = s.lines().next().unwrap_or("").trim().to_string();
    if flat.chars().count() <= max_chars {
        flat
    } else {
        let mut out: String = flat.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

#[inline]
fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    let tt = t.clamp(0.0, 1.0);
    ((a as f32) + ((b as f32) - (a as f32)) * tt).round() as u8
}

// ---------------------------------------------------------------------------
// Raw Win32 FFI (Zero External Crates)
// ---------------------------------------------------------------------------

mod ffi {
    use std::ffi::c_void;

    pub type BOOL = i32;
    pub type BYTE = u8;
    pub type WORD = u16;
    pub type DWORD = u32;
    pub type UINT = u32;
    pub type LONG = i32;
    pub type ATOM = u16;
    pub type WPARAM = usize;
    pub type LPARAM = isize;
    pub type LRESULT = isize;
    pub type COLORREF = u32;

    pub type HANDLE = *mut c_void;
    pub type HWND = HANDLE;
    pub type HINSTANCE = HANDLE;
    pub type HMODULE = HANDLE;
    pub type HDC = HANDLE;
    pub type HBITMAP = HANDLE;
    pub type HICON = HANDLE;
    pub type HCURSOR = HANDLE;
    pub type HBRUSH = HANDLE;
    pub type HFONT = HANDLE;
    pub type HMENU = HANDLE;
    pub type HGDIOBJ = HANDLE;

    pub type WNDPROC =
        Option<unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT>;
    pub type WNDENUMPROC = Option<unsafe extern "system" fn(HWND, LPARAM) -> BOOL>;
    pub type TIMERPROC = Option<unsafe extern "system" fn(HWND, UINT, usize, DWORD)>;

    pub const WS_POPUP: DWORD = 0x8000_0000;
    pub const WS_EX_LAYERED: DWORD = 0x0008_0000;
    pub const WS_EX_TOPMOST: DWORD = 0x0000_0008;
    pub const WS_EX_TOOLWINDOW: DWORD = 0x0000_0080;
    pub const WS_EX_TRANSPARENT: DWORD = 0x0000_0020;
    pub const WS_EX_NOACTIVATE: DWORD = 0x0800_0000;

    pub const SW_HIDE: i32 = 0;
    pub const SW_SHOWNORMAL: i32 = 1;
    pub const SW_SHOWNOACTIVATE: i32 = 4;
    pub const SW_SHOW: i32 = 5;

    pub const HWND_TOPMOST: HWND = (-1isize) as HWND;
    pub const SWP_NOACTIVATE: UINT = 0x0010;
    pub const SWP_SHOWWINDOW: UINT = 0x0040;

    pub const SM_CXSCREEN: i32 = 0;
    pub const SM_CYSCREEN: i32 = 1;

    pub const WM_DESTROY: UINT = 0x0002;
    pub const WM_KEYDOWN: UINT = 0x0100;
    pub const WM_CHAR: UINT = 0x0102;
    pub const WM_COMMAND: UINT = 0x0111;
    pub const WM_TIMER: UINT = 0x0113;
    pub const WM_MOUSEMOVE: UINT = 0x0200;
    pub const WM_LBUTTONUP: UINT = 0x0202;
    pub const WM_RBUTTONUP: UINT = 0x0205;
    pub const WM_MOUSELEAVE: UINT = 0x02A3;

    pub const VK_LBUTTON: i32 = 0x01;
    pub const VK_CONTROL: i32 = 0x11;
    pub const VK_MENU: i32 = 0x12;
    pub const VK_ESCAPE: i32 = 0x1B;
    pub const VK_SPACE: i32 = 0x20;

    pub const MOUSEEVENTF_LEFTDOWN: DWORD = 0x0002;
    pub const MOUSEEVENTF_LEFTUP: DWORD = 0x0004;

    pub const TME_LEAVE: DWORD = 0x0000_0002;
    pub const IDC_ARROW: *const u16 = 32512usize as *const u16;
    pub const CF_UNICODETEXT: UINT = 13;
    pub const ERROR_ALREADY_EXISTS: DWORD = 183;

    pub const BI_RGB: DWORD = 0;
    pub const DIB_RGB_COLORS: UINT = 0;
    pub const AC_SRC_OVER: BYTE = 0x00;
    pub const AC_SRC_ALPHA: BYTE = 0x01;
    pub const ULW_ALPHA: DWORD = 0x0000_0002;

    pub const TRANSPARENT: i32 = 1;
    pub const DEFAULT_CHARSET: DWORD = 1;
    pub const OUT_DEFAULT_PRECIS: DWORD = 0;
    pub const CLIP_DEFAULT_PRECIS: DWORD = 0;
    pub const ANTIALIASED_QUALITY: DWORD = 4;
    pub const DEFAULT_PITCH: DWORD = 0;
    pub const FF_SWISS: DWORD = 2 << 4;

    pub const DT_TOP: UINT = 0x0000_0000;
    pub const DT_LEFT: UINT = 0x0000_0000;
    pub const DT_CENTER: UINT = 0x0000_0001;
    pub const DT_VCENTER: UINT = 0x0000_0004;
    pub const DT_WORDBREAK: UINT = 0x0000_0010;
    pub const DT_SINGLELINE: UINT = 0x0000_0020;
    pub const DT_NOPREFIX: UINT = 0x0000_0800;
    pub const DT_END_ELLIPSIS: UINT = 0x0000_8000;

    pub const NIM_ADD: DWORD = 0x0000_0000;
    pub const NIM_DELETE: DWORD = 0x0000_0002;
    pub const NIF_MESSAGE: UINT = 0x0000_0001;
    pub const NIF_ICON: UINT = 0x0000_0002;
    pub const NIF_TIP: UINT = 0x0000_0004;

    pub const MF_STRING: UINT = 0x0000_0000;
    pub const MF_SEPARATOR: UINT = 0x0000_0800;
    pub const TPM_RIGHTBUTTON: UINT = 0x0002;
    pub const TPM_BOTTOMALIGN: UINT = 0x0020;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct POINT {
        pub x: LONG,
        pub y: LONG,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct SIZE {
        pub cx: LONG,
        pub cy: LONG,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct RECT {
        pub left: LONG,
        pub top: LONG,
        pub right: LONG,
        pub bottom: LONG,
    }

    #[repr(C)]
    pub struct MSG {
        pub hwnd: HWND,
        pub message: UINT,
        pub w_param: WPARAM,
        pub l_param: LPARAM,
        pub time: DWORD,
        pub pt: POINT,
    }

    #[repr(C)]
    pub struct WNDCLASSEXW {
        pub cb_size: UINT,
        pub style: UINT,
        pub lpfn_wnd_proc: WNDPROC,
        pub cb_cls_extra: i32,
        pub cb_wnd_extra: i32,
        pub h_instance: HINSTANCE,
        pub h_icon: HICON,
        pub h_cursor: HCURSOR,
        pub h_br_background: HBRUSH,
        pub lpsz_menu_name: *const u16,
        pub lpsz_class_name: *const u16,
        pub h_icon_sm: HICON,
    }

    #[repr(C)]
    pub struct BITMAPINFOHEADER {
        pub bi_size: DWORD,
        pub bi_width: LONG,
        pub bi_height: LONG,
        pub bi_planes: WORD,
        pub bi_bit_count: WORD,
        pub bi_compression: DWORD,
        pub bi_size_image: DWORD,
        pub bi_x_pels_per_meter: LONG,
        pub bi_y_pels_per_meter: LONG,
        pub bi_clr_used: DWORD,
        pub bi_clr_important: DWORD,
    }

    #[repr(C)]
    pub struct RGBQUAD {
        pub rgb_blue: BYTE,
        pub rgb_green: BYTE,
        pub rgb_red: BYTE,
        pub rgb_reserved: BYTE,
    }

    #[repr(C)]
    pub struct BITMAPINFO {
        pub bmi_header: BITMAPINFOHEADER,
        pub bmi_colors: [RGBQUAD; 1],
    }

    #[repr(C)]
    pub struct BLENDFUNCTION {
        pub blend_op: BYTE,
        pub blend_flags: BYTE,
        pub source_constant_alpha: BYTE,
        pub alpha_format: BYTE,
    }

    #[repr(C)]
    pub struct ICONINFO {
        pub f_icon: BOOL,
        pub x_hotspot: DWORD,
        pub y_hotspot: DWORD,
        pub hbm_mask: HBITMAP,
        pub hbm_color: HBITMAP,
    }

    #[repr(C)]
    pub struct TRACKMOUSEEVENT {
        pub cb_size: DWORD,
        pub dw_flags: DWORD,
        pub hwnd_track: HWND,
        pub dw_hover_time: DWORD,
    }

    #[repr(C)]
    pub struct NOTIFYICONDATAW {
        pub cb_size: DWORD,
        pub hwnd: HWND,
        pub u_id: UINT,
        pub u_flags: UINT,
        pub u_callback_message: UINT,
        pub h_icon: HICON,
        pub sz_tip: [u16; 128],
        pub dw_state: DWORD,
        pub dw_state_mask: DWORD,
        pub sz_info: [u16; 256],
        pub u_timeout_or_version: UINT,
        pub sz_info_title: [u16; 64],
        pub dw_info_flags: DWORD,
        pub guid_item: [u8; 16],
        pub h_balloon_icon: HICON,
    }

    #[repr(C)]
    pub struct SYSTEMTIME {
        pub w_year: WORD,
        pub w_month: WORD,
        pub w_day_of_week: WORD,
        pub w_day: WORD,
        pub w_hour: WORD,
        pub w_minute: WORD,
        pub w_second: WORD,
        pub w_milliseconds: WORD,
    }

    #[link(name = "kernel32")]
    extern "system" {
        pub fn GetModuleHandleW(lp_module_name: *const u16) -> HMODULE;
        pub fn GetLastError() -> DWORD;
        pub fn CreateMutexW(
            lp_mutex_attributes: *mut c_void,
            b_initial_owner: BOOL,
            lp_name: *const u16,
        ) -> HANDLE;
        pub fn CloseHandle(h_object: HANDLE) -> BOOL;
        pub fn GetLocalTime(lp_system_time: *mut SYSTEMTIME);
        pub fn GlobalLock(h_mem: HANDLE) -> *mut c_void;
        pub fn GlobalUnlock(h_mem: HANDLE) -> BOOL;
    }

    #[link(name = "user32")]
    extern "system" {
        pub fn RegisterClassExW(lpwcx: *const WNDCLASSEXW) -> ATOM;
        pub fn CreateWindowExW(
            dw_ex_style: DWORD,
            lp_class_name: *const u16,
            lp_window_name: *const u16,
            dw_style: DWORD,
            x: i32,
            y: i32,
            n_width: i32,
            n_height: i32,
            h_wnd_parent: HWND,
            h_menu: HMENU,
            h_instance: HINSTANCE,
            lp_param: *mut c_void,
        ) -> HWND;
        pub fn DefWindowProcW(hwnd: HWND, msg: UINT, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
        pub fn DestroyWindow(hwnd: HWND) -> BOOL;
        pub fn ShowWindow(hwnd: HWND, n_cmd_show: i32) -> BOOL;
        pub fn UpdateWindow(hwnd: HWND) -> BOOL;
        pub fn SetWindowPos(
            hwnd: HWND,
            h_wnd_insert_after: HWND,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            u_flags: UINT,
        ) -> BOOL;
        pub fn GetWindowRect(hwnd: HWND, lp_rect: *mut RECT) -> BOOL;
        pub fn GetSystemMetrics(n_index: i32) -> i32;
        pub fn GetMessageW(
            lp_msg: *mut MSG,
            hwnd: HWND,
            w_msg_filter_min: UINT,
            w_msg_filter_max: UINT,
        ) -> BOOL;
        pub fn TranslateMessage(lp_msg: *const MSG) -> BOOL;
        pub fn DispatchMessageW(lp_msg: *const MSG) -> LRESULT;
        pub fn PostMessageW(hwnd: HWND, msg: UINT, wparam: WPARAM, lparam: LPARAM) -> BOOL;
        pub fn PostQuitMessage(n_exit_code: i32);
        pub fn SetTimer(
            hwnd: HWND,
            n_id_event: usize,
            u_elapse: UINT,
            lp_timer_func: TIMERPROC,
        ) -> usize;
        pub fn KillTimer(hwnd: HWND, u_id_event: usize) -> BOOL;
        pub fn SetForegroundWindow(hwnd: HWND) -> BOOL;
        pub fn GetForegroundWindow() -> HWND;
        pub fn SetFocus(hwnd: HWND) -> HWND;
        pub fn GetCursorPos(lp_point: *mut POINT) -> BOOL;
        pub fn SetCursorPos(x: i32, y: i32) -> BOOL;
        pub fn mouse_event(
            dw_flags: DWORD,
            dx: DWORD,
            dy: DWORD,
            dw_data: DWORD,
            dw_extra_info: usize,
        );
        pub fn GetAsyncKeyState(v_key: i32) -> i16;
        pub fn TrackMouseEvent(lp_event_track: *mut TRACKMOUSEEVENT) -> BOOL;
        pub fn LoadCursorW(h_instance: HINSTANCE, lp_cursor_name: *const u16) -> HCURSOR;
        pub fn CreateIconIndirect(piconinfo: *const ICONINFO) -> HICON;
        pub fn DestroyIcon(h_icon: HICON) -> BOOL;
        pub fn GetDC(hwnd: HWND) -> HDC;
        pub fn ReleaseDC(hwnd: HWND, hdc: HDC) -> i32;
        pub fn UpdateLayeredWindow(
            hwnd: HWND,
            hdc_dst: HDC,
            ppt_dst: *mut POINT,
            psize: *mut SIZE,
            hdc_src: HDC,
            ppt_src: *mut POINT,
            cr_key: COLORREF,
            pblend: *mut BLENDFUNCTION,
            dw_flags: DWORD,
        ) -> BOOL;
        pub fn DrawTextW(
            hdc: HDC,
            lpch_text: *const u16,
            cch_text: i32,
            lprc: *mut RECT,
            format: UINT,
        ) -> i32;
        pub fn EnumWindows(lp_enum_func: WNDENUMPROC, l_param: LPARAM) -> BOOL;
        pub fn EnumChildWindows(
            hwnd_parent: HWND,
            lp_enum_func: WNDENUMPROC,
            l_param: LPARAM,
        ) -> BOOL;
        pub fn IsWindowVisible(hwnd: HWND) -> BOOL;
        pub fn GetWindowTextLengthW(hwnd: HWND) -> i32;
        pub fn GetWindowTextW(hwnd: HWND, lp_string: *mut u16, n_max_count: i32) -> i32;
        pub fn CreatePopupMenu() -> HMENU;
        pub fn AppendMenuW(
            h_menu: HMENU,
            u_flags: UINT,
            u_id_new_item: usize,
            lp_new_item: *const u16,
        ) -> BOOL;
        pub fn TrackPopupMenu(
            h_menu: HMENU,
            u_flags: UINT,
            x: i32,
            y: i32,
            n_reserved: i32,
            hwnd: HWND,
            prc_rect: *const RECT,
        ) -> BOOL;
        pub fn DestroyMenu(h_menu: HMENU) -> BOOL;
        pub fn OpenClipboard(hwnd_new_owner: HWND) -> BOOL;
        pub fn CloseClipboard() -> BOOL;
        pub fn GetClipboardData(u_format: UINT) -> HANDLE;
    }

    #[link(name = "gdi32")]
    extern "system" {
        pub fn CreateCompatibleDC(hdc: HDC) -> HDC;
        pub fn DeleteDC(hdc: HDC) -> BOOL;
        pub fn CreateDIBSection(
            hdc: HDC,
            pbmi: *const BITMAPINFO,
            usage: UINT,
            ppv_bits: *mut *mut c_void,
            h_section: HANDLE,
            offset: DWORD,
        ) -> HBITMAP;
        pub fn CreateBitmap(
            n_width: i32,
            n_height: i32,
            n_planes: UINT,
            n_bit_count: UINT,
            lp_bits: *const c_void,
        ) -> HBITMAP;
        pub fn SelectObject(hdc: HDC, h: HGDIOBJ) -> HGDIOBJ;
        pub fn DeleteObject(ho: HGDIOBJ) -> BOOL;
        pub fn CreateFontW(
            c_height: i32,
            c_width: i32,
            c_escapement: i32,
            c_orientation: i32,
            c_weight: i32,
            b_italic: DWORD,
            b_underline: DWORD,
            b_strike_out: DWORD,
            i_char_set: DWORD,
            i_out_precision: DWORD,
            i_clip_precision: DWORD,
            i_quality: DWORD,
            i_pitch_and_family: DWORD,
            psz_face_name: *const u16,
        ) -> HFONT;
        pub fn SetBkMode(hdc: HDC, mode: i32) -> i32;
        pub fn SetTextColor(hdc: HDC, color: COLORREF) -> COLORREF;
        pub fn GetTextExtentPoint32W(
            hdc: HDC,
            lp_string: *const u16,
            c: i32,
            psizl: *mut SIZE,
        ) -> BOOL;
    }

    #[link(name = "shell32")]
    extern "system" {
        pub fn Shell_NotifyIconW(dw_message: DWORD, lp_data: *const NOTIFYICONDATAW) -> BOOL;
        pub fn ShellExecuteW(
            hwnd: HWND,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> HINSTANCE;
    }
}
