use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{mpsc, Mutex, OnceLock};
use std::thread;
use std::time::Instant;

use crate::brain::{self, Outcome, Settings};
use crate::core::Command;
use crate::thoughts;

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static EXT_STATUS: OnceLock<Mutex<String>> = OnceLock::new();

pub fn set_status(s: &str) {
    let lock = EXT_STATUS.get_or_init(|| Mutex::new(String::new()));
    if let Ok(mut g) = lock.lock() {
        *g = s.to_string();
    }
    let raw = MAIN_HWND.load(Ordering::Relaxed);
    if raw != 0 {
        unsafe {
            PostMessageW(raw as HWND, WM_APP_STATUS, 0, 0);
        }
    }
}

pub fn run() {
    unsafe {
        let _ = SetProcessDPIAware();

        let mut gp_token: usize = 0;
        let gp_input = GdiplusStartupInput {
            gdiplus_version: 1,
            debug_event_callback: null(),
            suppress_background_thread: 0,
            suppress_external_codecs: 0,
        };
        if GdiplusStartup(&mut gp_token, &gp_input, null_mut()) != 0 {
            return;
        }

        let hinstance = GetModuleHandleW(null());
        let main_cls = wide("RavenNotchWnd");
        let thought_cls = wide("RavenThoughtWnd");

        let wc_main = WNDCLASSEXW {
            cb_size: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfn_wnd_proc: Some(main_wnd_proc),
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance: hinstance,
            h_icon: null_mut(),
            h_cursor: LoadCursorW(null_mut(), IDC_ARROW),
            h_br_background: null_mut(),
            lpsz_menu_name: null(),
            lpsz_class_name: main_cls.as_ptr(),
            h_icon_sm: null_mut(),
        };
        RegisterClassExW(&wc_main);

        let wc_thought = WNDCLASSEXW {
            cb_size: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfn_wnd_proc: Some(thought_wnd_proc),
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance: hinstance,
            h_icon: null_mut(),
            h_cursor: LoadCursorW(null_mut(), IDC_ARROW),
            h_br_background: null_mut(),
            lpsz_menu_name: null(),
            lpsz_class_name: thought_cls.as_ptr(),
            h_icon_sm: null_mut(),
        };
        RegisterClassExW(&wc_thought);

        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let init_win_w = (IDLE_W as i32) + PAD_X * 2;
        let init_win_h = (IDLE_H as i32) + PAD_B;
        let init_x = (screen_w - init_win_w) / 2;

        let title = wide("Raven");
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            main_cls.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            init_x,
            0,
            init_win_w,
            init_win_h,
            null_mut(),
            null_mut(),
            hinstance,
            null_mut(),
        );
        if hwnd.is_null() {
            GdiplusShutdown(gp_token);
            return;
        }

        MAIN_HWND.store(hwnd as isize, Ordering::Relaxed);

        let thought_title = wide("Raven Thoughts");
        let thought_hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            thought_cls.as_ptr(),
            thought_title.as_ptr(),
            WS_POPUP,
            (screen_w - THOUGHT_WIN_W) / 2,
            (IDLE_H as i32) + 12,
            THOUGHT_WIN_W,
            THOUGHT_WIN_H,
            hwnd,
            null_mut(),
            hinstance,
            null_mut(),
        );

        let settings = brain::load_settings();
        let tray_icon = create_tray_icon();
        add_tray_icon(hwnd, tray_icon);

        let (tx, rx) = mpsc::channel();
        APP.with(|cell| {
            *cell.borrow_mut() = Some(AppState::new(hwnd, thought_hwnd, tray_icon, settings, screen_w, tx, rx));
        });

        render_main();
        SetTimer(hwnd, TIMER_ANIM, 16, None);
        SetTimer(hwnd, TIMER_POLL, 450, None);

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        remove_tray_icon(hwnd);
        if !tray_icon.is_null() {
            DestroyIcon(tray_icon);
        }
        MAIN_HWND.store(0, Ordering::Relaxed);
        APP.with(|cell| {
            *cell.borrow_mut() = None;
        });
        GdiplusShutdown(gp_token);
    }
}

// ---------------------------------------------------------------------------
// Constants & Palette (2026 Premium Obsidian + Amber Glass)
// ---------------------------------------------------------------------------

const IDLE_W: f32 = 224.0;
const IDLE_H: f32 = 38.0;
const EXPAND_W: f32 = 590.0;
const EXPAND_BASE_H: f32 = 142.0;
const SETTINGS_W: f32 = 590.0;
const SETTINGS_H: f32 = 398.0;
const PAD_X: i32 = 30;
const PAD_B: i32 = 36;

const THOUGHT_WIN_W: i32 = 440;
const THOUGHT_WIN_H: i32 = 146;

const TIMER_ANIM: usize = 1;
const TIMER_POLL: usize = 2;

const WM_APP_EVENT: u32 = 0x8000 + 101;
const WM_APP_STATUS: u32 = 0x8000 + 102;
const WM_APP_TRAY: u32 = 0x8000 + 103;

const TRAY_ID: u32 = 1001;
const MENU_OPEN: usize = 2001;
const MENU_SETTINGS: usize = 2002;
const MENU_THOUGHTS: usize = 2003;
const MENU_QUIT: usize = 2004;

// ARGB colors
const fn argb(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

const COL_BG_TOP: u32 = argb(248, 28, 25, 24);      // rich warm obsidian
const COL_BG_MID: u32 = argb(250, 14, 14, 17);      // near-black
const COL_BG_BOT: u32 = argb(253, 8, 8, 11);        // velvety void

const COL_AMBER: u32 = argb(255, 245, 158, 11);     // #F59E0B
const COL_AMBER_HI: u32 = argb(255, 251, 191, 36);  // #FBBF24
const COL_AMBER_LO: u32 = argb(255, 217, 119, 6);   // #D97706
const COL_EMERALD: u32 = argb(255, 52, 211, 153);   // #34D399 listening
const COL_ROSE: u32 = argb(255, 248, 113, 113);     // #F87171 error / risky

const COL_TEXT: u32 = argb(255, 248, 250, 252);     // crisp white primary
const COL_TEXT_SEC: u32 = argb(255, 148, 163, 184); // muted slate secondary
const COL_TEXT_DIM: u32 = argb(255, 100, 116, 139); // subtle hint

const COL_BORDER: u32 = argb(42, 255, 255, 255);    // hairline outer rim
const COL_HIGHLIGHT: u32 = argb(62, 255, 255, 255); // inset top highlight

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

thread_local! {
    static APP: RefCell<Option<AppState>> = RefCell::new(None);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Idle,
    Expanded,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AgentState {
    Ready,
    Listening,
    Working,
    Confirm,
    Done,
    Error,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FocusField {
    Prompt,
    FgKey,
    BackupKey,
    Model,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HitId {
    None,
    Orb,
    PromptInput,
    SendBtn,
    GearBtn,
    BoltBtn,
    YesBtn,
    NoBtn,
    FgKeyInput,
    BackupKeyInput,
    ModelInput,
    VoiceToggle,
    ThoughtsToggle,
    ConfirmToggle,
    TestKeyBtn,
    SaveBtn,
    CloseBtn,
}

enum UiEvent {
    OutcomeReady(Outcome),
    KeyTested(String),
}

struct HitRect {
    id: HitId,
    rect: RectF,
}

struct AppState {
    hwnd: HWND,
    thought_hwnd: HWND,
    tray_icon: HICON,
    screen_w: i32,

    mode: Mode,
    agent: AgentState,
    settings: Settings,
    focus: FocusField,

    prompt: String,
    reply_text: String,
    status_label: String,
    pending_confirm: Option<String>,
    pending_job: Option<String>,
    key_test_msg: String,
    testing_key: bool,

    thoughts_open: bool,
    thought_text: String,
    thought_timing: String,

    // Settings editor draft strings
    draft_fg: String,
    draft_backup: String,
    draft_model: String,

    // Spring animation state
    cur_w: f32,
    cur_h: f32,
    vel_w: f32,
    vel_h: f32,
    tgt_w: f32,
    tgt_h: f32,
    win_w: i32,
    win_h: i32,

    voice_anim: f32,
    thoughts_anim: f32,
    confirm_anim: f32,

    // Interactive states
    hover: HitId,
    pressed: HitId,
    hits: Vec<HitRect>,
    hotkey_held: bool,
    in_menu: bool,
    last_frame: Instant,
    elapsed: f32,
    last_status_tick: f32,

    // Async bridge
    tx: mpsc::Sender<UiEvent>,
    rx: mpsc::Receiver<UiEvent>,
}

impl AppState {
    fn new(
        hwnd: HWND,
        thought_hwnd: HWND,
        tray_icon: HICON,
        settings: Settings,
        screen_w: i32,
        tx: mpsc::Sender<UiEvent>,
        rx: mpsc::Receiver<UiEvent>,
    ) -> Self {
        let voice_a = if settings.voice { 1.0 } else { 0.0 };
        let th_a = if settings.thoughts { 1.0 } else { 0.0 };
        let cf_a = if settings.confirm_risky { 1.0 } else { 0.0 };
        Self {
            hwnd,
            thought_hwnd,
            tray_icon,
            screen_w,
            mode: Mode::Idle,
            agent: AgentState::Ready,
            draft_fg: settings.foreground_key.clone(),
            draft_backup: settings.backup_key.clone(),
            draft_model: settings.live_model.clone(),
            thoughts_open: settings.thoughts,
            settings,
            focus: FocusField::Prompt,
            prompt: String::new(),
            reply_text: String::new(),
            status_label: "READY".to_string(),
            pending_confirm: None,
            pending_job: None,
            key_test_msg: String::new(),
            testing_key: false,
            thought_text: String::new(),
            thought_timing: String::new(),
            cur_w: IDLE_W,
            cur_h: IDLE_H,
            vel_w: 0.0,
            vel_h: 0.0,
            tgt_w: IDLE_W,
            tgt_h: IDLE_H,
            win_w: (IDLE_W as i32) + PAD_X * 2,
            win_h: (IDLE_H as i32) + PAD_B,
            voice_anim: voice_a,
            thoughts_anim: th_a,
            confirm_anim: cf_a,
            hover: HitId::None,
            pressed: HitId::None,
            hits: Vec::new(),
            hotkey_held: false,
            in_menu: false,
            last_frame: Instant::now(),
            elapsed: 0.0,
            last_status_tick: 0.0,
            tx,
            rx,
        }
    }

    fn sync_targets(&mut self) {
        match self.mode {
            Mode::Idle => {
                self.tgt_w = IDLE_W;
                self.tgt_h = IDLE_H;
            }
            Mode::Settings => {
                self.tgt_w = SETTINGS_W;
                self.tgt_h = SETTINGS_H;
            }
            Mode::Expanded => {
                self.tgt_w = EXPAND_W;
                let mut h = EXPAND_BASE_H;
                if let Some(ref c) = self.pending_confirm {
                    let lines = estimate_lines(c, 70);
                    h += 24.0 + (lines as f32) * 18.0 + 44.0;
                } else if !self.reply_text.is_empty() {
                    let lines = estimate_lines(&self.reply_text, 74).min(10);
                    h += 22.0 + (lines as f32) * 18.5 + 14.0;
                }
                self.tgt_h = h;
            }
        }
    }

    fn open_expanded(&mut self) {
        self.mode = Mode::Expanded;
        self.focus = FocusField::Prompt;
        self.sync_targets();
        unsafe {
            SetForegroundWindow(self.hwnd);
            SetFocus(self.hwnd);
        }
    }

    fn open_settings(&mut self) {
        self.draft_fg = self.settings.foreground_key.clone();
        self.draft_backup = self.settings.backup_key.clone();
        self.draft_model = self.settings.live_model.clone();
        self.key_test_msg.clear();
        self.mode = Mode::Settings;
        self.focus = FocusField::FgKey;
        self.sync_targets();
        unsafe {
            SetForegroundWindow(self.hwnd);
            SetFocus(self.hwnd);
        }
    }

    fn collapse_idle(&mut self) {
        if self.mode != Mode::Idle {
            self.mode = Mode::Idle;
            self.hover = HitId::None;
            self.pressed = HitId::None;
            self.sync_targets();
        }
    }

    fn save_draft_settings(&mut self) {
        self.settings.foreground_key = self.draft_fg.trim().to_string();
        self.settings.backup_key = self.draft_backup.trim().to_string();
        self.settings.live_model = self.draft_model.trim().to_string();
        let _ = brain::save_settings(&self.settings);
        self.thoughts_open = self.settings.thoughts;
        self.status_label = "SAVED".to_string();
        self.agent = AgentState::Done;
        self.last_status_tick = self.elapsed;
        self.mode = Mode::Expanded;
        self.focus = FocusField::Prompt;
        self.sync_targets();
    }

    fn submit_prompt(&mut self) {
        let q = self.prompt.trim().to_string();
        if q.is_empty() {
            return;
        }
        self.prompt.clear();
        self.pending_confirm = None;
        self.reply_text.clear();
        self.agent = AgentState::Working;
        self.status_label = "THINKING".to_string();
        self.sync_targets();

        let settings = self.settings.clone();
        let voice = settings.voice;
        let tx = self.tx.clone();
        let hwnd_raw = self.hwnd as isize;
        thread::spawn(move || {
            let outcome = brain::handle(&settings, &q, voice);
            let _ = tx.send(UiEvent::OutcomeReady(outcome));
            unsafe {
                PostMessageW(hwnd_raw as HWND, WM_APP_EVENT, 0, 0);
            }
        });
    }

    fn apply_outcome(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Reply(text) => {
                self.pending_confirm = None;
                self.pending_job = None;
                if self.settings.voice { speak_reply(&text); }
                self.reply_text = text;
                self.agent = AgentState::Done;
                self.status_label = "READY".to_string();
                self.last_status_tick = self.elapsed;
                if self.mode == Mode::Idle {
                    self.mode = Mode::Expanded;
                }
            }
            Outcome::Confirm(prompt) => {
                self.reply_text.clear();
                self.pending_confirm = Some(prompt);
                self.agent = AgentState::Confirm;
                self.status_label = "CONFIRM".to_string();
                if self.mode == Mode::Idle {
                    self.mode = Mode::Expanded;
                }
            }
            Outcome::Desktop(cmd, msg) => {
                self.pending_confirm = None;
                let note = execute_desktop_command(cmd, &msg);
                self.reply_text = note;
                self.agent = AgentState::Done;
                self.status_label = "DONE".to_string();
                self.last_status_tick = self.elapsed;
                if self.mode == Mode::Idle {
                    self.mode = Mode::Expanded;
                }
            }
            Outcome::Background(job_id) => {
                self.pending_confirm = None;
                self.pending_job = Some(job_id.clone());
                self.reply_text = format!("Working in background ({})", job_id);
                self.agent = AgentState::Working;
                self.status_label = "WORKING".to_string();
                if self.mode == Mode::Idle {
                    self.mode = Mode::Expanded;
                }
            }
        }
        self.sync_targets();
    }

    fn trigger_confirm(&mut self, accepted: bool) {
        let Some(confirm_text) = self.pending_confirm.take() else {
            return;
        };
        if !accepted {
            self.reply_text = "Cancelled.".to_string();
            self.agent = AgentState::Ready;
            self.status_label = "READY".to_string();
            self.sync_targets();
            return;
        }
        self.agent = AgentState::Working;
        self.status_label = "WORKING".to_string();
        self.sync_targets();

        let settings = self.settings.clone();
        let tx = self.tx.clone();
        let hwnd_raw = self.hwnd as isize;
        let msg = format!("YES {}", confirm_text);
        thread::spawn(move || {
            let outcome = brain::handle(&settings, &msg, false);
            let _ = tx.send(UiEvent::OutcomeReady(outcome));
            unsafe {
                PostMessageW(hwnd_raw as HWND, WM_APP_EVENT, 0, 0);
            }
        });
    }

    fn test_active_key(&mut self) {
        if self.testing_key {
            return;
        }
        let key = if !self.draft_fg.trim().is_empty() {
            self.draft_fg.trim().to_string()
        } else {
            self.draft_backup.trim().to_string()
        };
        self.testing_key = true;
        self.key_test_msg = "Testing…".to_string();
        let tx = self.tx.clone();
        let hwnd_raw = self.hwnd as isize;
        thread::spawn(move || {
            let res = brain::test_key(&key);
            let _ = tx.send(UiEvent::KeyTested(res));
            unsafe {
                PostMessageW(hwnd_raw as HWND, WM_APP_EVENT, 0, 0);
            }
        });
    }

    fn active_field_mut(&mut self) -> &mut String {
        match self.focus {
            FocusField::Prompt => &mut self.prompt,
            FocusField::FgKey => &mut self.draft_fg,
            FocusField::BackupKey => &mut self.draft_backup,
            FocusField::Model => &mut self.draft_model,
        }
    }

    fn step_animation(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.001, 0.05);
        self.last_frame = now;
        self.elapsed += dt;

        // Damped spring morph (crisp Dynamic Island / Raycast feel)
        let stiffness = 210.0;
        let damping = 22.0;

        let fw = (self.tgt_w - self.cur_w) * stiffness - self.vel_w * damping;
        self.vel_w += fw * dt;
        self.cur_w += self.vel_w * dt;
        if (self.tgt_w - self.cur_w).abs() < 0.35 && self.vel_w.abs() < 1.0 {
            self.cur_w = self.tgt_w;
            self.vel_w = 0.0;
        }

        let fh = (self.tgt_h - self.cur_h) * stiffness - self.vel_h * damping;
        self.vel_h += fh * dt;
        self.cur_h += self.vel_h * dt;
        if (self.tgt_h - self.cur_h).abs() < 0.35 && self.vel_h.abs() < 1.0 {
            self.cur_h = self.tgt_h;
            self.vel_h = 0.0;
        }

        // Smooth toggle transitions
        let t_speed = (dt * 14.0).min(1.0);
        let tv = if self.settings.voice { 1.0 } else { 0.0 };
        let tt = if self.settings.thoughts { 1.0 } else { 0.0 };
        let tc = if self.settings.confirm_risky { 1.0 } else { 0.0 };
        self.voice_anim += (tv - self.voice_anim) * t_speed;
        self.thoughts_anim += (tt - self.thoughts_anim) * t_speed;
        self.confirm_anim += (tc - self.confirm_anim) * t_speed;

        // Hold Ctrl+Alt+Space detection (press & release)
        unsafe {
            let held = GetAsyncKeyState(VK_CONTROL) < 0
                && GetAsyncKeyState(VK_MENU) < 0
                && GetAsyncKeyState(VK_SPACE) < 0;
            if held && !self.hotkey_held {
                self.hotkey_held = true;
                self.open_expanded();
                self.agent = AgentState::Listening;
                self.status_label = "LISTENING".to_string();
            } else if !held && self.hotkey_held {
                self.hotkey_held = false;
                if !self.prompt.trim().is_empty() {
                    self.submit_prompt();
                } else {
                    self.agent = AgentState::Ready;
                    self.status_label = "READY".to_string();
                }
            }
        }

        // Auto-calm transient DONE/SAVED status back to READY
        if self.agent == AgentState::Done && (self.elapsed - self.last_status_tick) > 4.0 {
            self.agent = AgentState::Ready;
            self.status_label = "READY".to_string();
        }
    }

    fn hit_test(&self, x: f32, y: f32) -> HitId {
        for h in self.hits.iter().rev() {
            if x >= h.rect.x
                && x <= h.rect.x + h.rect.w
                && y >= h.rect.y
                && y <= h.rect.y + h.rect.h
            {
                return h.id;
            }
        }
        HitId::None
    }
}

fn execute_desktop_command(cmd: Command, msg: &str) -> String {
    match cmd {
        Command::Open(_) | Command::Delete(_) | Command::Click(..) | Command::Time
        | Command::Calculate(_) | Command::Note(_) | Command::Chat(_) => {
            if msg.is_empty() {
                "Action completed.".to_string()
            } else {
                msg.to_string()
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Window Procedures
// ---------------------------------------------------------------------------

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    match msg {
        WM_TIMER => {
            if wparam == TIMER_ANIM {
                let do_thought = APP.with(|cell| {
                    if let Some(ref mut st) = *cell.borrow_mut() {
                        st.step_animation();
                        st.thoughts_open
                    } else {
                        false
                    }
                });
                render_main();
                if do_thought {
                    render_thoughts();
                } else {
                    hide_thoughts();
                }
            } else if wparam == TIMER_POLL {
                poll_background_and_thoughts();
            }
            0
        }
        WM_APP_EVENT => {
            APP.with(|cell| {
                if let Some(ref mut st) = *cell.borrow_mut() {
                    while let Ok(ev) = st.rx.try_recv() {
                        match ev {
                            UiEvent::OutcomeReady(out) => st.apply_outcome(out),
                            UiEvent::KeyTested(res) => {
                                st.testing_key = false;
                                st.key_test_msg = res;
                            }
                        }
                    }
                }
            });
            render_main();
            0
        }
        WM_APP_STATUS => {
            let new_status = EXT_STATUS
                .get()
                .and_then(|m| m.lock().ok().map(|g| g.clone()))
                .unwrap_or_default();
            if !new_status.is_empty() {
                APP.with(|cell| {
                    if let Some(ref mut st) = *cell.borrow_mut() {
                        st.status_label = new_status.to_uppercase();
                    }
                });
                render_main();
            }
            0
        }
        WM_APP_TRAY => {
            let ev = (lparam & 0xFFFF) as u32;
            if ev == WM_LBUTTONUP {
                APP.with(|cell| {
                    if let Some(ref mut st) = *cell.borrow_mut() {
                        if st.mode == Mode::Idle {
                            st.open_expanded();
                        } else {
                            st.collapse_idle();
                        }
                    }
                });
                render_main();
            } else if ev == WM_RBUTTONUP {
                show_tray_menu(hwnd);
            }
            0
        }
        WM_RBUTTONUP => {
            show_tray_menu(hwnd);
            0
        }
        WM_MOUSEMOVE => {
            let x = lo_word(lparam) as f32;
            let y = hi_word(lparam) as f32;
            let mut tme = TRACKMOUSEEVENT {
                cb_size: size_of::<TRACKMOUSEEVENT>() as u32,
                dw_flags: TME_LEAVE,
                hwnd_track: hwnd,
                dw_hover_time: 0,
            };
            TrackMouseEvent(&mut tme);
            APP.with(|cell| {
                if let Some(ref mut st) = *cell.borrow_mut() {
                    st.hover = st.hit_test(x, y);
                }
            });
            0
        }
        WM_MOUSELEAVE => {
            APP.with(|cell| {
                if let Some(ref mut st) = *cell.borrow_mut() {
                    st.hover = HitId::None;
                    st.pressed = HitId::None;
                }
            });
            0
        }
        WM_LBUTTONDOWN => {
            let x = lo_word(lparam) as f32;
            let y = hi_word(lparam) as f32;
            APP.with(|cell| {
                if let Some(ref mut st) = *cell.borrow_mut() {
                    SetFocus(hwnd);
                    let id = st.hit_test(x, y);
                    st.pressed = id;
                    if st.mode == Mode::Idle && y <= IDLE_H {
                        st.open_expanded();
                    }
                }
            });
            render_main();
            0
        }
        WM_LBUTTONUP => {
            let x = lo_word(lparam) as f32;
            let y = hi_word(lparam) as f32;
            APP.with(|cell| {
                if let Some(ref mut st) = *cell.borrow_mut() {
                    let hit = st.hit_test(x, y);
                    let was = st.pressed;
                    st.pressed = HitId::None;
                    if hit == was {
                        handle_click(st, hit);
                    }
                }
            });
            render_main();
            0
        }
        WM_ACTIVATE => {
            let active = (wparam & 0xFFFF) as u32;
            if active == WA_INACTIVE {
                APP.with(|cell| {
                    if let Some(ref mut st) = *cell.borrow_mut() {
                        if !st.in_menu {
                            st.collapse_idle();
                        }
                    }
                });
                render_main();
            }
            0
        }
        WM_KEYDOWN => {
            let vk = wparam as i32;
            if vk == VK_ESCAPE {
                APP.with(|cell| {
                    if let Some(ref mut st) = *cell.borrow_mut() {
                        st.collapse_idle();
                    }
                });
                render_main();
                return 0;
            }
            if vk == 0x56 && GetKeyState(VK_CONTROL) < 0 {
                let pasted = read_clipboard_text(hwnd);
                if !pasted.is_empty() {
                    APP.with(|cell| {
                        if let Some(ref mut st) = *cell.borrow_mut() {
                            if st.mode != Mode::Idle {
                                let clean: String = pasted.chars().filter(|c| *c != '\r' && *c != '\n').collect();
                                st.active_field_mut().push_str(&clean);
                            }
                        }
                    });
                    render_main();
                }
                return 0;
            }
            0
        }
        WM_CHAR => {
            let code = wparam as u32;
            APP.with(|cell| {
                if let Some(ref mut st) = *cell.borrow_mut() {
                    if st.mode == Mode::Idle {
                        return;
                    }
                    match code {
                        0x08 => {
                            st.active_field_mut().pop();
                        }
                        0x0D => {
                            if st.mode == Mode::Expanded {
                                st.submit_prompt();
                            } else if st.mode == Mode::Settings {
                                st.save_draft_settings();
                            }
                        }
                        0x09 => {
                            if st.mode == Mode::Settings {
                                st.focus = match st.focus {
                                    FocusField::FgKey => FocusField::BackupKey,
                                    FocusField::BackupKey => FocusField::Model,
                                    _ => FocusField::FgKey,
                                };
                            }
                        }
                        c if c >= 0x20 && c != 0x7F => {
                            if let Some(ch) = char::from_u32(c) {
                                st.active_field_mut().push(ch);
                            }
                        }
                        _ => {}
                    }
                }
            });
            render_main();
            0
        }
        WM_COMMAND => {
            let cmd = wparam & 0xFFFF;
            match cmd {
                MENU_OPEN => {
                    APP.with(|cell| {
                        if let Some(ref mut st) = *cell.borrow_mut() {
                            st.open_expanded();
                        }
                    });
                    render_main();
                }
                MENU_SETTINGS => {
                    APP.with(|cell| {
                        if let Some(ref mut st) = *cell.borrow_mut() {
                            st.open_settings();
                        }
                    });
                    render_main();
                }
                MENU_THOUGHTS => {
                    APP.with(|cell| {
                        if let Some(ref mut st) = *cell.borrow_mut() {
                            st.thoughts_open = !st.thoughts_open;
                            st.settings.thoughts = st.thoughts_open;
                            let _ = brain::save_settings(&st.settings);
                        }
                    });
                    render_main();
                }
                MENU_QUIT => {
                    PostQuitMessage(0);
                }
                _ => {}
            }
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn thought_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn handle_click(st: &mut AppState, hit: HitId) {
    match hit {
        HitId::Orb => {
            if st.mode == Mode::Idle {
                st.open_expanded();
            } else {
                st.collapse_idle();
            }
        }
        HitId::PromptInput => st.focus = FocusField::Prompt,
        HitId::SendBtn => st.submit_prompt(),
        HitId::GearBtn => {
            if st.mode == Mode::Settings {
                st.mode = Mode::Expanded;
                st.focus = FocusField::Prompt;
                st.sync_targets();
            } else {
                st.open_settings();
            }
        }
        HitId::BoltBtn => {
            st.thoughts_open = !st.thoughts_open;
            st.settings.thoughts = st.thoughts_open;
            let _ = brain::save_settings(&st.settings);
        }
        HitId::YesBtn => st.trigger_confirm(true),
        HitId::NoBtn => st.trigger_confirm(false),
        HitId::FgKeyInput => st.focus = FocusField::FgKey,
        HitId::BackupKeyInput => st.focus = FocusField::BackupKey,
        HitId::ModelInput => st.focus = FocusField::Model,
        HitId::VoiceToggle => {
            st.settings.voice = !st.settings.voice;
        }
        HitId::ThoughtsToggle => {
            st.settings.thoughts = !st.settings.thoughts;
            st.thoughts_open = st.settings.thoughts;
        }
        HitId::ConfirmToggle => {
            st.settings.confirm_risky = !st.settings.confirm_risky;
        }
        HitId::TestKeyBtn => st.test_active_key(),
        HitId::SaveBtn => st.save_draft_settings(),
        HitId::CloseBtn => {
            st.mode = Mode::Expanded;
            st.focus = FocusField::Prompt;
            st.sync_targets();
        }
        HitId::None => {}
    }
}

fn speak_reply(text: &str) {
    // Instant Windows text-to-speech (SAPI), hidden window.
    let clean: String = text.chars().filter(|c| *c != '\'' && *c != '"' && *c != '`').take(600).collect();
    if clean.trim().is_empty() { return; }
    std::thread::spawn(move || {
        let script = format!("Add-Type -AssemblyName System.Speech; $s=New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.Rate=1; $s.Speak('{}')", clean);
        let mut cmd = std::process::Command::new("powershell");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        let _ = cmd.args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script]).output();
    });
}

fn poll_background_and_thoughts() {
    APP.with(|cell| {
        if let Some(ref mut st) = *cell.borrow_mut() {
            if let Some(ref job_id) = st.pending_job.clone() {
                {
                    let cp = brain::read_checkpoint(job_id);
                    if cp.starts_with("state=done") || cp.starts_with("state=parked") {
                        st.reply_text = cp;
                        st.pending_job = None;
                        st.agent = AgentState::Done;
                        st.status_label = "READY".to_string();
                        st.last_status_tick = st.elapsed;
                        st.sync_targets();
                    }
                }
            }
            if st.thoughts_open {
                if let Some(blk) = thoughts::next_block() {
                    st.thought_text = blk;
                }
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Modern GDI+ Rendering (Layered Per-Pixel Alpha)
// ---------------------------------------------------------------------------

fn render_main() {
    APP.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let Some(ref mut st) = *borrow else {
            return;
        };

        let pill_w = st.cur_w.max(IDLE_W);
        let pill_h = st.cur_h.max(IDLE_H);
        let win_w = (pill_w.ceil() as i32) + PAD_X * 2;
        let win_h = (pill_h.ceil() as i32) + PAD_B;
        st.win_w = win_w;
        st.win_h = win_h;
        st.hits.clear();

        let px = PAD_X as f32;
        let py = 0.0_f32;
        let win_x = (st.screen_w - win_w) / 2;

        unsafe {
            let screen_dc = GetDC(null_mut());
            let mem_dc = CreateCompatibleDC(screen_dc);
            let mut bits: *mut c_void = null_mut();
            let bmi = BITMAPINFO {
                bmi_header: BITMAPINFOHEADER {
                    bi_size: size_of::<BITMAPINFOHEADER>() as u32,
                    bi_width: win_w,
                    bi_height: -win_h, // top-down
                    bi_planes: 1,
                    bi_bit_count: 32,
                    bi_compression: BI_RGB,
                    bi_size_image: 0,
                    bi_x_pels_per_meter: 0,
                    bi_y_pels_per_meter: 0,
                    bi_clr_used: 0,
                    bi_clr_important: 0,
                },
                bmi_colors: [0],
            };
            let hbmp = CreateDIBSection(mem_dc, &bmi, 0, &mut bits, null_mut(), 0);
            if hbmp.is_null() || bits.is_null() {
                DeleteDC(mem_dc);
                ReleaseDC(null_mut(), screen_dc);
                return;
            }
            let old_bmp = SelectObject(mem_dc, hbmp as *mut c_void);

            let mut gp_bmp: *mut c_void = null_mut();
            let mut g: *mut c_void = null_mut();
            const PIXEL_FORMAT_32BPP_PARGB: i32 = 0x000E200B;

            if GdipCreateBitmapFromScan0(win_w, win_h, win_w * 4, PIXEL_FORMAT_32BPP_PARGB, bits as *mut u8, &mut gp_bmp) == 0
                && GdipGetImageGraphicsContext(gp_bmp, &mut g) == 0
            {
                GdipSetSmoothingMode(g, 4); // AntiAlias
                GdipSetTextRenderingHint(g, 4); // AntiAlias (clean over alpha)
                GdipSetPixelOffsetMode(g, 2); // HighQuality
                GdipGraphicsClear(g, 0x00000000);

                // 1) Soft layered shadow behind notch
                let radius = if pill_h < 60.0 { 19.0 } else { 24.0 };
                draw_layered_shadow(g, px, py, pill_w, pill_h, radius);

                // 2) Notch silhouette path (flush top edge)
                let notch_path = create_notch_path(px, py, pill_w, pill_h, radius);

                // Rich near-black vertical gradient fill
                fill_vertical_gradient(g, notch_path, px, py, pill_h, COL_BG_TOP, COL_BG_MID, COL_BG_BOT);

                // Clip all content strictly inside the pill (no text outside pill!)
                GdipSetClipPath(g, notch_path, 0);

                // Subtle top glass sheen band
                let sheen_rect = RectF::new(px, py, pill_w, (pill_h * 0.36).min(56.0));
                fill_rect_linear_v(g, sheen_rect, argb(20, 255, 255, 255), argb(0, 255, 255, 255));

                // Subtle warm amber ambient glow radiating from top-left orb area
                let glow_alpha = match st.agent {
                    AgentState::Listening => 52,
                    AgentState::Working => 44,
                    AgentState::Confirm => 50,
                    AgentState::Error => 42,
                    _ => 24,
                };
                let glow_col = match st.agent {
                    AgentState::Listening => argb(glow_alpha, 52, 211, 153),
                    AgentState::Error => argb(glow_alpha, 248, 113, 113),
                    _ => argb(glow_alpha, 245, 158, 11),
                };
                draw_radial_glow(g, px + 36.0, py + 24.0, 145.0, glow_col);

                // 3) Mode content
                if pill_h < 68.0 {
                    render_idle_content(g, st, px, py, pill_w, pill_h);
                } else if st.mode == Mode::Settings {
                    render_settings_content(g, st, px, py, pill_w, pill_h);
                } else {
                    render_expanded_content(g, st, px, py, pill_w, pill_h);
                }

                // Hairline inset top highlight
                let mut hi_pen: *mut c_void = null_mut();
                if GdipCreatePen1(COL_HIGHLIGHT, 1.0, 2, &mut hi_pen) == 0 {
                    GdipDrawLine(g, hi_pen, px + 16.0, py + 0.8, px + pill_w - 16.0, py + 0.8);
                    GdipDeletePen(hi_pen);
                }

                // Reset clip for crisp outer hairline border
                GdipResetClip(g);

                let border_col = match st.agent {
                    AgentState::Listening => argb(110, 52, 211, 153),
                    AgentState::Confirm => argb(120, 245, 158, 11),
                    AgentState::Working => argb(82, 245, 158, 11),
                    _ => COL_BORDER,
                };
                let mut b_pen: *mut c_void = null_mut();
                if GdipCreatePen1(border_col, 1.0, 2, &mut b_pen) == 0 {
                    GdipDrawPath(g, b_pen, notch_path);
                    GdipDeletePen(b_pen);
                }

                GdipDeletePath(notch_path);
                GdipDeleteGraphics(g);
                GdipDisposeImage(gp_bmp);
            }

            let dst = POINT { x: win_x, y: 0 };
            let size = SIZE { cx: win_w, cy: win_h };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                blend_op: AC_SRC_OVER,
                blend_flags: 0,
                source_constant_alpha: 255,
                alpha_format: AC_SRC_ALPHA,
            };
            UpdateLayeredWindow(
                st.hwnd,
                screen_dc,
                &dst,
                &size,
                mem_dc,
                &src,
                0,
                &blend,
                ULW_ALPHA,
            );

            SelectObject(mem_dc, old_bmp);
            DeleteObject(hbmp as *mut c_void);
            DeleteDC(mem_dc);
            ReleaseDC(null_mut(), screen_dc);
        }
    });
}

fn render_idle_content(g: *mut c_void, st: &mut AppState, px: f32, py: f32, pw: f32, ph: f32) {
    let cy = py + ph * 0.5;
    draw_orb(g, px + 24.0, cy, 9.0, st.agent, st.elapsed, false);
    st.hits.push(HitRect {
        id: HitId::Orb,
        rect: RectF::new(px, py, pw, ph),
    });

    draw_text(
        g,
        "Raven",
        RectF::new(px + 42.0, py, 86.0, ph),
        13.0,
        true,
        COL_TEXT,
        0,
        1,
        true,
    );

    let chip_w = 68.0;
    let chip_h = 20.0;
    let chip_x = px + pw - chip_w - 14.0;
    let chip_y = cy - chip_h * 0.5;
    let dot_col = status_dot_color(st.agent);
    draw_status_chip(g, chip_x, chip_y, chip_w, chip_h, &st.status_label, dot_col);
}

fn render_expanded_content(g: *mut c_void, st: &mut AppState, px: f32, py: f32, pw: f32, ph: f32) {
    // Top header bar
    let hdr_y = py + 14.0;
    draw_orb(g, px + 34.0, hdr_y + 15.0, 12.5, st.agent, st.elapsed, true);
    st.hits.push(HitRect {
        id: HitId::Orb,
        rect: RectF::new(px + 16.0, hdr_y, 36.0, 32.0),
    });

    draw_text(
        g,
        "Raven",
        RectF::new(px + 58.0, hdr_y, 76.0, 30.0),
        15.0,
        true,
        COL_TEXT,
        0,
        1,
        true,
    );

    let dot_col = status_dot_color(st.agent);
    draw_status_chip(g, px + 124.0, hdr_y + 4.0, 88.0, 22.0, &st.status_label, dot_col);

    // Subtle hidden speech indicator while holding hotkey
    if st.agent == AgentState::Listening {
        let pulse = (st.elapsed * 6.0).sin() * 0.5 + 0.5;
        let col = argb((170.0 + pulse * 85.0) as u8, 52, 211, 153);
        draw_text(
            g,
            "Hold active • Release to send",
            RectF::new(px + 224.0, hdr_y, 240.0, 30.0),
            11.5,
            false,
            col,
            0,
            1,
            true,
        );
    }

    // Bolt button (thoughts overlay)
    let bolt_rect = RectF::new(px + pw - 92.0, hdr_y, 32.0, 32.0);
    let bolt_hover = st.hover == HitId::BoltBtn;
    let bolt_active = st.thoughts_open;
    draw_icon_button(g, bolt_rect, bolt_hover, bolt_active);
    draw_bolt_icon(
        g,
        bolt_rect.x + 16.0,
        bolt_rect.y + 16.0,
        if bolt_active || bolt_hover { COL_AMBER_HI } else { COL_TEXT_SEC },
    );
    st.hits.push(HitRect { id: HitId::BoltBtn, rect: bolt_rect });

    // Gear button (settings)
    let gear_rect = RectF::new(px + pw - 52.0, hdr_y, 32.0, 32.0);
    let gear_hover = st.hover == HitId::GearBtn;
    draw_icon_button(g, gear_rect, gear_hover, false);
    draw_gear_icon(
        g,
        gear_rect.x + 16.0,
        gear_rect.y + 16.0,
        if gear_hover { COL_AMBER_HI } else { COL_TEXT_SEC },
    );
    st.hits.push(HitRect { id: HitId::GearBtn, rect: gear_rect });

    // Input well
    let inp_rect = RectF::new(px + 20.0, py + 56.0, pw - 40.0, 44.0);
    let focused = st.focus == FocusField::Prompt;
    draw_input_box(g, inp_rect, focused);
    st.hits.push(HitRect { id: HitId::PromptInput, rect: inp_rect });

    // Send pill inside input right edge
    let send_rect = RectF::new(inp_rect.x + inp_rect.w - 80.0, inp_rect.y + 7.0, 72.0, 30.0);
    let send_hover = st.hover == HitId::SendBtn;
    let send_press = st.pressed == HitId::SendBtn;
    draw_primary_pill(g, send_rect, "Send", send_hover, send_press);
    st.hits.push(HitRect { id: HitId::SendBtn, rect: send_rect });

    // Input text or placeholder + blinking amber caret
    let text_rect = RectF::new(inp_rect.x + 14.0, inp_rect.y, inp_rect.w - 104.0, inp_rect.h);
    if st.prompt.is_empty() {
        draw_text(
            g,
            "Ask Raven anything…",
            text_rect,
            13.5,
            false,
            COL_TEXT_DIM,
            0,
            1,
            true,
        );
        if focused && ((st.elapsed * 1.9).fract() < 0.55) {
            draw_caret(g, text_rect.x, inp_rect.y + 12.0, 20.0);
        }
    } else {
        draw_text(
            g,
            &st.prompt,
            text_rect,
            13.5,
            false,
            COL_TEXT,
            0,
            1,
            true,
        );
        if focused && ((st.elapsed * 1.9).fract() < 0.55) {
            let tw = measure_text_width(g, &st.prompt, 13.5, false);
            let cx = (text_rect.x + tw + 1.5).min(text_rect.x + text_rect.w - 2.0);
            draw_caret(g, cx, inp_rect.y + 12.0, 20.0);
        }
    }

    // Keyboard hint chips
    let hy = py + 109.0;
    let mut hx = px + 22.0;
    hx += draw_hint_chip(g, hx, hy, "Ctrl+Alt+Space", "Hold");
    hx += draw_hint_chip(g, hx + 8.0, hy, "Enter", "Send") + 8.0;
    let _ = draw_hint_chip(g, hx + 8.0, hy, "Esc", "Collapse");

    // Divider & Reply / Confirm section
    let content_y = py + EXPAND_BASE_H;
    if ph > EXPAND_BASE_H + 14.0 {
        unsafe {
            let mut pen: *mut c_void = null_mut();
            if GdipCreatePen1(argb(26, 255, 255, 255), 1.0, 2, &mut pen) == 0 {
                GdipDrawLine(g, pen, px + 22.0, content_y - 4.0, px + pw - 22.0, content_y - 4.0);
                GdipDeletePen(pen);
            }
        }
        if let Some(ref confirm_msg) = st.pending_confirm {
            let msg_rect = RectF::new(px + 24.0, content_y + 8.0, pw - 48.0, (ph - EXPAND_BASE_H - 62.0).max(24.0));
            draw_text(g, confirm_msg, msg_rect, 13.0, false, COL_TEXT, 0, 0, false);

            let by = py + ph - 46.0;
            let yes_rect = RectF::new(px + pw - 190.0, by, 80.0, 30.0);
            let no_rect = RectF::new(px + pw - 100.0, by, 76.0, 30.0);
            draw_primary_pill(g, yes_rect, "Yes", st.hover == HitId::YesBtn, st.pressed == HitId::YesBtn);
            draw_secondary_pill(g, no_rect, "No", st.hover == HitId::NoBtn, st.pressed == HitId::NoBtn);
            st.hits.push(HitRect { id: HitId::YesBtn, rect: yes_rect });
            st.hits.push(HitRect { id: HitId::NoBtn, rect: no_rect });
        } else if !st.reply_text.is_empty() {
            let r_rect = RectF::new(px + 24.0, content_y + 8.0, pw - 48.0, (ph - EXPAND_BASE_H - 22.0).max(24.0));
            draw_text(g, &st.reply_text, r_rect, 13.0, false, COL_TEXT, 0, 0, false);
        }
    }
}

fn render_settings_content(g: *mut c_void, st: &mut AppState, px: f32, py: f32, pw: f32, ph: f32) {
    // Header
    draw_orb(g, px + 34.0, py + 29.0, 10.5, st.agent, st.elapsed, false);
    draw_text(
        g,
        "Settings",
        RectF::new(px + 54.0, py + 14.0, 120.0, 30.0),
        15.0,
        true,
        COL_TEXT,
        0,
        1,
        true,
    );
    draw_status_chip(g, px + 132.0, py + 18.0, 86.0, 22.0, "BLACK GLASS", COL_AMBER);

    let close_top = RectF::new(px + pw - 52.0, py + 14.0, 32.0, 30.0);
    draw_icon_button(g, close_top, st.hover == HitId::CloseBtn, false);
    draw_text(
        g,
        "×",
        close_top,
        16.0,
        false,
        if st.hover == HitId::CloseBtn { COL_AMBER_HI } else { COL_TEXT_SEC },
        1,
        1,
        true,
    );
    st.hits.push(HitRect { id: HitId::CloseBtn, rect: close_top });

    let lx = px + 24.0;
    let fw = pw - 48.0;

    // Foreground Key
    draw_text(g, "FOREGROUND API KEY", RectF::new(lx, py + 58.0, fw, 16.0), 10.0, true, COL_TEXT_SEC, 0, 1, true);
    let fg_rect = RectF::new(lx, py + 76.0, fw, 34.0);
    draw_input_box(g, fg_rect, st.focus == FocusField::FgKey);
    draw_masked_text(g, &st.draft_fg, fg_rect, st.focus == FocusField::FgKey, st.elapsed);
    st.hits.push(HitRect { id: HitId::FgKeyInput, rect: fg_rect });

    // Backup Key
    draw_text(g, "BACKUP API KEY", RectF::new(lx, py + 120.0, fw, 16.0), 10.0, true, COL_TEXT_SEC, 0, 1, true);
    let bk_rect = RectF::new(lx, py + 138.0, fw, 34.0);
    draw_input_box(g, bk_rect, st.focus == FocusField::BackupKey);
    draw_masked_text(g, &st.draft_backup, bk_rect, st.focus == FocusField::BackupKey, st.elapsed);
    st.hits.push(HitRect { id: HitId::BackupKeyInput, rect: bk_rect });

    // Live Model
    draw_text(g, "LIVE MODEL", RectF::new(lx, py + 182.0, fw, 16.0), 10.0, true, COL_TEXT_SEC, 0, 1, true);
    let md_rect = RectF::new(lx, py + 200.0, fw, 34.0);
    draw_input_box(g, md_rect, st.focus == FocusField::Model);
    let md_text_rect = RectF::new(md_rect.x + 12.0, md_rect.y, md_rect.w - 24.0, md_rect.h);
    if st.draft_model.is_empty() {
        draw_text(g, "e.g. gemini-2.5-flash", md_text_rect, 12.5, false, COL_TEXT_DIM, 0, 1, true);
    } else {
        draw_text(g, &st.draft_model, md_text_rect, 12.5, false, COL_TEXT, 0, 1, true);
    }
    if st.focus == FocusField::Model && ((st.elapsed * 1.9).fract() < 0.55) {
        let tw = measure_text_width(g, &st.draft_model, 12.5, false);
        draw_caret(g, (md_text_rect.x + tw + 1.0).min(md_text_rect.x + md_text_rect.w - 2.0), md_rect.y + 8.0, 18.0);
    }
    st.hits.push(HitRect { id: HitId::ModelInput, rect: md_rect });

    // iOS Toggles row
    let ty = py + 250.0;
    let col_w = (fw - 24.0) / 3.0;
    let t1 = draw_toggle_card(g, lx, ty, col_w, 46.0, "Voice replies", st.voice_anim, st.hover == HitId::VoiceToggle);
    let t2 = draw_toggle_card(g, lx + col_w + 12.0, ty, col_w, 46.0, "Thoughts", st.thoughts_anim, st.hover == HitId::ThoughtsToggle);
    let t3 = draw_toggle_card(g, lx + (col_w + 12.0) * 2.0, ty, col_w, 46.0, "Confirm Risky", st.confirm_anim, st.hover == HitId::ConfirmToggle);
    st.hits.push(HitRect { id: HitId::VoiceToggle, rect: t1 });
    st.hits.push(HitRect { id: HitId::ThoughtsToggle, rect: t2 });
    st.hits.push(HitRect { id: HitId::ConfirmToggle, rect: t3 });

    // Test key button + inline result
    let test_rect = RectF::new(lx, py + 312.0, 108.0, 30.0);
    draw_secondary_pill(
        g,
        test_rect,
        if st.testing_key { "Testing…" } else { "Test key" },
        st.hover == HitId::TestKeyBtn,
        st.pressed == HitId::TestKeyBtn,
    );
    st.hits.push(HitRect { id: HitId::TestKeyBtn, rect: test_rect });

    if !st.key_test_msg.is_empty() {
        let msg_col = if st.key_test_msg.to_lowercase().contains("ok")
            || st.key_test_msg.to_lowercase().contains("valid")
            || st.key_test_msg.to_lowercase().contains("success")
        {
            COL_EMERALD
        } else {
            COL_AMBER_HI
        };
        draw_text(
            g,
            &st.key_test_msg,
            RectF::new(lx + 118.0, py + 312.0, fw - 120.0, 30.0),
            11.5,
            false,
            msg_col,
            0,
            1,
            true,
        );
    }

    // Bottom Save / Close bar
    let by = py + ph - 44.0;
    let save_rect = RectF::new(px + pw - 190.0, by, 84.0, 30.0);
    let close_rect = RectF::new(px + pw - 96.0, by, 72.0, 30.0);
    draw_primary_pill(g, save_rect, "Save", st.hover == HitId::SaveBtn, st.pressed == HitId::SaveBtn);
    draw_secondary_pill(g, close_rect, "Close", st.hover == HitId::CloseBtn, st.pressed == HitId::CloseBtn);
    st.hits.push(HitRect { id: HitId::SaveBtn, rect: save_rect });
    st.hits.push(HitRect { id: HitId::CloseBtn, rect: close_rect });
}

fn render_thoughts() {
    APP.with(|cell| {
        let borrow = cell.borrow();
        let Some(ref st) = *borrow else {
            return;
        };
        if st.thought_hwnd.is_null() {
            return;
        }
        let x = (st.screen_w - THOUGHT_WIN_W) / 2;
        let y = (st.cur_h.ceil() as i32) + 12;

        unsafe {
            ShowWindow(st.thought_hwnd, SW_SHOWNOACTIVATE);
            let screen_dc = GetDC(null_mut());
            let mem_dc = CreateCompatibleDC(screen_dc);
            let mut bits: *mut c_void = null_mut();
            let bmi = BITMAPINFO {
                bmi_header: BITMAPINFOHEADER {
                    bi_size: size_of::<BITMAPINFOHEADER>() as u32,
                    bi_width: THOUGHT_WIN_W,
                    bi_height: -THOUGHT_WIN_H,
                    bi_planes: 1,
                    bi_bit_count: 32,
                    bi_compression: BI_RGB,
                    bi_size_image: 0,
                    bi_x_pels_per_meter: 0,
                    bi_y_pels_per_meter: 0,
                    bi_clr_used: 0,
                    bi_clr_important: 0,
                },
                bmi_colors: [0],
            };
            let hbmp = CreateDIBSection(mem_dc, &bmi, 0, &mut bits, null_mut(), 0);
            if hbmp.is_null() || bits.is_null() {
                DeleteDC(mem_dc);
                ReleaseDC(null_mut(), screen_dc);
                return;
            }
            let old_bmp = SelectObject(mem_dc, hbmp as *mut c_void);

            let mut gp_bmp: *mut c_void = null_mut();
            let mut g: *mut c_void = null_mut();
            if GdipCreateBitmapFromScan0(THOUGHT_WIN_W, THOUGHT_WIN_H, THOUGHT_WIN_W * 4, 0x000E200B, bits as *mut u8, &mut gp_bmp) == 0
                && GdipGetImageGraphicsContext(gp_bmp, &mut g) == 0
            {
                GdipSetSmoothingMode(g, 4);
                GdipSetTextRenderingHint(g, 4);
                GdipGraphicsClear(g, 0x00000000);

                let px = 16.0;
                let py = 6.0;
                let pw = (THOUGHT_WIN_W as f32) - 32.0;
                let ph = (THOUGHT_WIN_H as f32) - 24.0;

                draw_layered_shadow(g, px, py, pw, ph, 16.0);
                let path = create_round_rect_path(px, py, pw, ph, 16.0);
                fill_vertical_gradient(g, path, px, py, ph, argb(232, 20, 18, 19), argb(238, 11, 11, 14), argb(242, 8, 8, 10));

                GdipSetClipPath(g, path, 0);
                // Amber left accent rail
                let rail = RectF::new(px + 2.0, py + 14.0, 3.0, ph - 28.0);
                fill_rect_linear_v(g, rail, COL_AMBER_HI, COL_AMBER_LO);

                draw_text(g, "THOUGHTS", RectF::new(px + 14.0, py + 10.0, 140.0, 18.0), 10.0, true, COL_AMBER_HI, 0, 1, true);
                if !st.thought_timing.is_empty() {
                    draw_text(g, &st.thought_timing, RectF::new(px + pw - 130.0, py + 10.0, 116.0, 18.0), 10.0, false, COL_TEXT_SEC, 2, 1, true);
                }

                let body = if st.thought_text.is_empty() {
                    "Listening for reasoning trace…"
                } else {
                    &st.thought_text
                };
                draw_text(g, body, RectF::new(px + 14.0, py + 30.0, pw - 26.0, ph - 40.0), 11.5, false, COL_TEXT_SEC, 0, 0, false);

                GdipResetClip(g);
                let mut pen: *mut c_void = null_mut();
                if GdipCreatePen1(argb(46, 255, 255, 255), 1.0, 2, &mut pen) == 0 {
                    GdipDrawPath(g, pen, path);
                    GdipDeletePen(pen);
                }
                GdipDeletePath(path);
                GdipDeleteGraphics(g);
                GdipDisposeImage(gp_bmp);
            }

            let dst = POINT { x, y };
            let size = SIZE { cx: THOUGHT_WIN_W, cy: THOUGHT_WIN_H };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                blend_op: AC_SRC_OVER,
                blend_flags: 0,
                source_constant_alpha: 255,
                alpha_format: AC_SRC_ALPHA,
            };
            UpdateLayeredWindow(st.thought_hwnd, screen_dc, &dst, &size, mem_dc, &src, 0, &blend, ULW_ALPHA);

            SelectObject(mem_dc, old_bmp);
            DeleteObject(hbmp as *mut c_void);
            DeleteDC(mem_dc);
            ReleaseDC(null_mut(), screen_dc);
        }
    });
}

fn hide_thoughts() {
    APP.with(|cell| {
        if let Some(ref st) = *cell.borrow() {
            if !st.thought_hwnd.is_null() {
                unsafe {
                    ShowWindow(st.thought_hwnd, SW_HIDE);
                }
            }
        }
    });
}

// ---------------------------------------------------------------------------
// GDI+ Component Primitives
// ---------------------------------------------------------------------------

fn status_dot_color(agent: AgentState) -> u32 {
    match agent {
        AgentState::Ready => COL_AMBER,
        AgentState::Listening => COL_EMERALD,
        AgentState::Working => COL_AMBER_HI,
        AgentState::Confirm => COL_AMBER_HI,
        AgentState::Done => COL_EMERALD,
        AgentState::Error => COL_ROSE,
    }
}

fn draw_orb(g: *mut c_void, cx: f32, cy: f32, r: f32, agent: AgentState, elapsed: f32, large: bool) {
    let pulse = (elapsed * 3.1).sin() * 0.5 + 0.5;

    // Outer ambient glow halo
    let halo_r = r * (if agent == AgentState::Listening { 2.5 + pulse * 0.8 } else { 2.1 + pulse * 0.25 });
    let halo_col = match agent {
        AgentState::Listening => argb((75.0 + pulse * 45.0) as u8, 52, 211, 153),
        AgentState::Working => argb(82, 251, 191, 36),
        AgentState::Error => argb(76, 248, 113, 113),
        _ => argb((52.0 + pulse * 24.0) as u8, 245, 158, 11),
    };
    draw_radial_glow(g, cx, cy, halo_r, halo_col);

    // Core gradient orb
    let (c1, c2) = match agent {
        AgentState::Listening => (argb(255, 110, 231, 183), argb(255, 5, 150, 105)),
        AgentState::Error => (argb(255, 252, 165, 165), argb(255, 220, 38, 38)),
        _ => (argb(255, 253, 224, 71), argb(255, 217, 119, 6)),
    };
    unsafe {
        let p1 = PointF { x: cx - r, y: cy - r };
        let p2 = PointF { x: cx + r, y: cy + r };
        let mut brush: *mut c_void = null_mut();
        if GdipCreateLineBrush(&p1, &p2, c1, c2, 1, &mut brush) == 0 {
            GdipFillEllipse(g, brush, cx - r, cy - r, r * 2.0, r * 2.0);
            GdipDeleteBrush(brush);
        }

        // Specular highlight dot inside orb
        let mut spec: *mut c_void = null_mut();
        if GdipCreateSolidFill(argb(135, 255, 255, 255), &mut spec) == 0 {
            let sr = r * 0.42;
            GdipFillEllipse(g, spec, cx - r * 0.46, cy - r * 0.50, sr, sr * 0.72);
            GdipDeleteBrush(spec);
        }

        // Expanding ring while listening
        if agent == AgentState::Listening {
            let phase = (elapsed * 1.4).fract();
            let rr = r + 3.0 + phase * (if large { 11.0 } else { 7.0 });
            let ra = ((1.0 - phase) * 190.0) as u8;
            let mut pen: *mut c_void = null_mut();
            if GdipCreatePen1(argb(ra, 52, 211, 153), 1.6, 2, &mut pen) == 0 {
                GdipDrawEllipse(g, pen, cx - rr, cy - rr, rr * 2.0, rr * 2.0);
                GdipDeletePen(pen);
            }
        }

        // Rotating working arc
        if agent == AgentState::Working {
            let rr = r + 3.8;
            let start = (elapsed * 320.0) % 360.0;
            let mut pen: *mut c_void = null_mut();
            if GdipCreatePen1(COL_AMBER_HI, 2.0, 2, &mut pen) == 0 {
                GdipSetPenStartCap(pen, 2);
                GdipSetPenEndCap(pen, 2);
                GdipDrawArc(g, pen, cx - rr, cy - rr, rr * 2.0, rr * 2.0, start, 115.0);
                GdipDeletePen(pen);
            }
        }
    }
}

fn draw_status_chip(g: *mut c_void, x: f32, y: f32, w: f32, h: f32, label: &str, dot_col: u32) {
    let path = create_round_rect_path(x, y, w, h, h * 0.5);
    unsafe {
        let mut fill: *mut c_void = null_mut();
        if GdipCreateSolidFill(argb(26, 255, 255, 255), &mut fill) == 0 {
            GdipFillPath(g, fill, path);
            GdipDeleteBrush(fill);
        }
        let mut pen: *mut c_void = null_mut();
        if GdipCreatePen1(argb(36, 255, 255, 255), 1.0, 2, &mut pen) == 0 {
            GdipDrawPath(g, pen, path);
            GdipDeletePen(pen);
        }
        GdipDeletePath(path);

        let mut dot: *mut c_void = null_mut();
        if GdipCreateSolidFill(dot_col, &mut dot) == 0 {
            GdipFillEllipse(g, dot, x + 8.0, y + h * 0.5 - 3.0, 6.0, 6.0);
            GdipDeleteBrush(dot);
        }
    }
    draw_text(
        g,
        label,
        RectF::new(x + 17.0, y, w - 22.0, h),
        9.0,
        true,
        COL_TEXT_SEC,
        0,
        1,
        true,
    );
}

fn draw_hint_chip(g: *mut c_void, x: f32, y: f32, key: &str, label: &str) -> f32 {
    let kw = measure_text_width(g, key, 10.0, true) + 12.0;
    let lw = measure_text_width(g, label, 10.5, false);
    let h = 19.0;
    let path = create_round_rect_path(x, y, kw, h, 5.0);
    unsafe {
        let mut fill: *mut c_void = null_mut();
        if GdipCreateSolidFill(argb(20, 255, 255, 255), &mut fill) == 0 {
            GdipFillPath(g, fill, path);
            GdipDeleteBrush(fill);
        }
        let mut pen: *mut c_void = null_mut();
        if GdipCreatePen1(argb(34, 255, 255, 255), 1.0, 2, &mut pen) == 0 {
            GdipDrawPath(g, pen, path);
            GdipDeletePen(pen);
        }
        GdipDeletePath(path);
    }
    draw_text(g, key, RectF::new(x, y, kw, h), 10.0, true, COL_TEXT_SEC, 1, 1, true);
    draw_text(g, label, RectF::new(x + kw + 5.0, y, lw + 8.0, h), 10.5, false, COL_TEXT_DIM, 0, 1, true);
    kw + lw + 12.0
}

fn draw_input_box(g: *mut c_void, r: RectF, focused: bool) {
    if focused {
        let glow_path = create_round_rect_path(r.x - 2.0, r.y - 2.0, r.w + 4.0, r.h + 4.0, 12.0);
        unsafe {
            let mut gp: *mut c_void = null_mut();
            if GdipCreatePen1(argb(72, 245, 158, 11), 3.0, 2, &mut gp) == 0 {
                GdipDrawPath(g, gp, glow_path);
                GdipDeletePen(gp);
            }
            GdipDeletePath(glow_path);
        }
    }
    let path = create_round_rect_path(r.x, r.y, r.w, r.h, 10.0);
    unsafe {
        let mut fill: *mut c_void = null_mut();
        if GdipCreateSolidFill(argb(185, 6, 6, 9), &mut fill) == 0 {
            GdipFillPath(g, fill, path);
            GdipDeleteBrush(fill);
        }
        let bc = if focused { argb(190, 245, 158, 11) } else { argb(38, 255, 255, 255) };
        let mut pen: *mut c_void = null_mut();
        if GdipCreatePen1(bc, 1.0, 2, &mut pen) == 0 {
            GdipDrawPath(g, pen, path);
            GdipDeletePen(pen);
        }
        GdipDeletePath(path);
    }
}

fn draw_masked_text(g: *mut c_void, val: &str, r: RectF, focused: bool, elapsed: f32) {
    let tr = RectF::new(r.x + 12.0, r.y, r.w - 24.0, r.h);
    if val.is_empty() {
        draw_text(g, "sk-… / AIza…", tr, 12.5, false, COL_TEXT_DIM, 0, 1, true);
        if focused && ((elapsed * 1.9).fract() < 0.55) {
            draw_caret(g, tr.x, r.y + 8.0, 18.0);
        }
    } else {
        let count = val.chars().count();
        let masked: String = if count > 8 {
            let tail: String = val.chars().skip(count - 4).collect();
            format!("{}{}", "•".repeat((count - 4).min(24)), tail)
        } else {
            "•".repeat(count)
        };
        draw_text(g, &masked, tr, 12.5, false, COL_TEXT, 0, 1, true);
        if focused && ((elapsed * 1.9).fract() < 0.55) {
            let tw = measure_text_width(g, &masked, 12.5, false);
            draw_caret(g, (tr.x + tw + 1.0).min(tr.x + tr.w - 2.0), r.y + 8.0, 18.0);
        }
    }
}

fn draw_primary_pill(g: *mut c_void, r: RectF, label: &str, hover: bool, press: bool) {
    let rr = if press {
        RectF::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 2.0)
    } else {
        r
    };
    if hover && !press {
        draw_radial_glow(g, rr.x + rr.w * 0.5, rr.y + rr.h * 0.5, rr.w * 0.72, argb(72, 245, 158, 11));
    }
    let path = create_round_rect_path(rr.x, rr.y, rr.w, rr.h, rr.h * 0.5);
    unsafe {
        let p1 = PointF { x: rr.x, y: rr.y };
        let p2 = PointF { x: rr.x, y: rr.y + rr.h };
        let top = if press { COL_AMBER_LO } else if hover { argb(255, 253, 210, 72) } else { COL_AMBER_HI };
        let bot = if press { argb(255, 180, 83, 9) } else { COL_AMBER_LO };
        let mut br: *mut c_void = null_mut();
        if GdipCreateLineBrush(&p1, &p2, top, bot, 1, &mut br) == 0 {
            GdipFillPath(g, br, path);
            GdipDeleteBrush(br);
        }
        GdipDeletePath(path);
    }
    draw_text(g, label, rr, 12.0, true, argb(255, 15, 12, 8), 1, 1, true);
}

fn draw_secondary_pill(g: *mut c_void, r: RectF, label: &str, hover: bool, press: bool) {
    let path = create_round_rect_path(r.x, r.y, r.w, r.h, r.h * 0.5);
    unsafe {
        let bg = if press {
            argb(46, 255, 255, 255)
        } else if hover {
            argb(34, 255, 255, 255)
        } else {
            argb(20, 255, 255, 255)
        };
        let mut fill: *mut c_void = null_mut();
        if GdipCreateSolidFill(bg, &mut fill) == 0 {
            GdipFillPath(g, fill, path);
            GdipDeleteBrush(fill);
        }
        let bc = if hover { argb(72, 245, 158, 11) } else { argb(42, 255, 255, 255) };
        let mut pen: *mut c_void = null_mut();
        if GdipCreatePen1(bc, 1.0, 2, &mut pen) == 0 {
            GdipDrawPath(g, pen, path);
            GdipDeletePen(pen);
        }
        GdipDeletePath(path);
    }
    draw_text(g, label, r, 11.5, true, if hover { COL_TEXT } else { COL_TEXT_SEC }, 1, 1, true);
}

fn draw_icon_button(g: *mut c_void, r: RectF, hover: bool, active: bool) {
    if hover || active {
        draw_radial_glow(g, r.x + r.w * 0.5, r.y + r.h * 0.5, 22.0, argb(if active { 64 } else { 42 }, 245, 158, 11));
    }
    let path = create_round_rect_path(r.x, r.y, r.w, r.h, 9.0);
    unsafe {
        let bg = if active {
            argb(40, 245, 158, 11)
        } else if hover {
            argb(28, 255, 255, 255)
        } else {
            argb(14, 255, 255, 255)
        };
        let mut fill: *mut c_void = null_mut();
        if GdipCreateSolidFill(bg, &mut fill) == 0 {
            GdipFillPath(g, fill, path);
            GdipDeleteBrush(fill);
        }
        let bc = if active || hover { argb(100, 245, 158, 11) } else { argb(28, 255, 255, 255) };
        let mut pen: *mut c_void = null_mut();
        if GdipCreatePen1(bc, 1.0, 2, &mut pen) == 0 {
            GdipDrawPath(g, pen, path);
            GdipDeletePen(pen);
        }
        GdipDeletePath(path);
    }
}

fn draw_gear_icon(g: *mut c_void, cx: f32, cy: f32, color: u32) {
    unsafe {
        let mut pen: *mut c_void = null_mut();
        if GdipCreatePen1(color, 1.5, 2, &mut pen) == 0 {
            GdipSetPenStartCap(pen, 2);
            GdipSetPenEndCap(pen, 2);
            let r = 4.6;
            GdipDrawEllipse(g, pen, cx - r, cy - r, r * 2.0, r * 2.0);
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (sn, cs) = a.sin_cos();
                GdipDrawLine(g, pen, cx + cs * 5.2, cy + sn * 5.2, cx + cs * 7.6, cy + sn * 7.6);
            }
            GdipDeletePen(pen);
        }
    }
}

fn draw_bolt_icon(g: *mut c_void, cx: f32, cy: f32, color: u32) {
    unsafe {
        let mut path: *mut c_void = null_mut();
        if GdipCreatePath(0, &mut path) == 0 {
            GdipAddPathLine(path, cx + 1.4, cy - 7.5, cx - 5.2, cy + 1.0);
            GdipAddPathLine(path, cx - 5.2, cy + 1.0, cx - 0.6, cy + 1.0);
            GdipAddPathLine(path, cx - 0.6, cy + 1.0, cx - 1.6, cy + 7.5);
            GdipAddPathLine(path, cx - 1.6, cy + 7.5, cx + 5.2, cy - 1.2);
            GdipAddPathLine(path, cx + 5.2, cy - 1.2, cx + 0.6, cy - 1.2);
            GdipClosePathFigure(path);

            let mut fill: *mut c_void = null_mut();
            if GdipCreateSolidFill(color, &mut fill) == 0 {
                GdipFillPath(g, fill, path);
                GdipDeleteBrush(fill);
            }
            GdipDeletePath(path);
        }
    }
}

fn draw_toggle_card(
    g: *mut c_void,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    anim: f32,
    hover: bool,
) -> RectF {
    let r = RectF::new(x, y, w, h);
    let path = create_round_rect_path(x, y, w, h, 10.0);
    unsafe {
        let bg = if hover { argb(26, 255, 255, 255) } else { argb(16, 255, 255, 255) };
        let mut fill: *mut c_void = null_mut();
        if GdipCreateSolidFill(bg, &mut fill) == 0 {
            GdipFillPath(g, fill, path);
            GdipDeleteBrush(fill);
        }
        let bc = if hover { argb(64, 245, 158, 11) } else { argb(28, 255, 255, 255) };
        let mut pen: *mut c_void = null_mut();
        if GdipCreatePen1(bc, 1.0, 2, &mut pen) == 0 {
            GdipDrawPath(g, pen, path);
            GdipDeletePen(pen);
        }
        GdipDeletePath(path);
    }

    draw_text(g, label, RectF::new(x + 12.0, y, w - 62.0, h), 11.5, true, COL_TEXT, 0, 1, true);

    // iOS pill toggle track
    let tw = 38.0;
    let th = 22.0;
    let tx = x + w - tw - 10.0;
    let ty = y + (h - th) * 0.5;
    let track = create_round_rect_path(tx, ty, tw, th, th * 0.5);
    unsafe {
        let tr_r = (50.0 + anim * 195.0) as u8;
        let tr_g = (52.0 + anim * 106.0) as u8;
        let tr_b = (58.0 - anim * 47.0) as u8;
        let mut fill: *mut c_void = null_mut();
        if GdipCreateSolidFill(argb(255, tr_r, tr_g, tr_b), &mut fill) == 0 {
            GdipFillPath(g, fill, track);
            GdipDeleteBrush(fill);
        }
        GdipDeletePath(track);

        // Crisp thumb knob
        let kr = 17.0;
        let kx = tx + 2.5 + anim * (tw - kr - 5.0);
        let ky = ty + 2.5;
        let mut thumb: *mut c_void = null_mut();
        if GdipCreateSolidFill(argb(255, 252, 252, 254), &mut thumb) == 0 {
            GdipFillEllipse(g, thumb, kx, ky, kr, kr);
            GdipDeleteBrush(thumb);
        }
    }
    r
}

fn draw_caret(g: *mut c_void, x: f32, y: f32, h: f32) {
    unsafe {
        let mut brush: *mut c_void = null_mut();
        if GdipCreateSolidFill(COL_AMBER_HI, &mut brush) == 0 {
            GdipFillRectangle(g, brush, x, y, 2.0, h);
            GdipDeleteBrush(brush);
        }
    }
}

fn draw_layered_shadow(g: *mut c_void, x: f32, y: f32, w: f32, h: f32, radius: f32) {
    let layers: [(f32, f32, u8); 6] = [
        (20.0, 14.0, 10),
        (15.0, 10.0, 14),
        (10.0, 7.0, 18),
        (6.0, 4.0, 22),
        (3.0, 2.0, 28),
        (1.0, 1.0, 32),
    ];
    for (spread, dy, alpha) in layers {
        let sp = create_notch_path(x - spread, y, w + spread * 2.0, h + dy + spread * 0.6, radius + spread * 0.4);
        unsafe {
            let mut br: *mut c_void = null_mut();
            if GdipCreateSolidFill(argb(alpha, 0, 0, 0), &mut br) == 0 {
                GdipFillPath(g, br, sp);
                GdipDeleteBrush(br);
            }
            GdipDeletePath(sp);
        }
    }
}

fn create_notch_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut c_void {
    let mut path: *mut c_void = null_mut();
    let rr = r.min(w * 0.45).min(h * 0.85);
    unsafe {
        GdipCreatePath(0, &mut path);
        // Flat top flush with y = 0, graceful rounded bottom corners
        GdipAddPathLine(path, x, y, x + w, y);
        GdipAddPathLine(path, x + w, y, x + w, y + h - rr);
        GdipAddPathArc(path, x + w - rr * 2.0, y + h - rr * 2.0, rr * 2.0, rr * 2.0, 0.0, 90.0);
        GdipAddPathLine(path, x + w - rr, y + h, x + rr, y + h);
        GdipAddPathArc(path, x, y + h - rr * 2.0, rr * 2.0, rr * 2.0, 90.0, 90.0);
        GdipClosePathFigure(path);
    }
    path
}

fn create_round_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut c_void {
    let mut path: *mut c_void = null_mut();
    let rr = r.min(w * 0.5).min(h * 0.5);
    unsafe {
        GdipCreatePath(0, &mut path);
        GdipAddPathArc(path, x, y, rr * 2.0, rr * 2.0, 180.0, 90.0);
        GdipAddPathArc(path, x + w - rr * 2.0, y, rr * 2.0, rr * 2.0, 270.0, 90.0);
        GdipAddPathArc(path, x + w - rr * 2.0, y + h - rr * 2.0, rr * 2.0, rr * 2.0, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - rr * 2.0, rr * 2.0, rr * 2.0, 90.0, 90.0);
        GdipClosePathFigure(path);
    }
    path
}

fn fill_vertical_gradient(
    g: *mut c_void,
    path: *mut c_void,
    x: f32,
    y: f32,
    h: f32,
    c_top: u32,
    c_mid: u32,
    c_bot: u32,
) {
    unsafe {
        let p1 = PointF { x, y };
        let p2 = PointF { x, y: y + h.max(2.0) };
        let mut br: *mut c_void = null_mut();
        if GdipCreateLineBrush(&p1, &p2, c_top, c_bot, 1, &mut br) == 0 {
            let cols = [c_top, c_mid, c_bot];
            let pos = [0.0_f32, 0.42_f32, 1.0_f32];
            GdipSetLinePresetBlend(br, cols.as_ptr(), pos.as_ptr(), 3);
            GdipFillPath(g, br, path);
            GdipDeleteBrush(br);
        }
    }
}

fn fill_rect_linear_v(g: *mut c_void, r: RectF, c1: u32, c2: u32) {
    unsafe {
        let p1 = PointF { x: r.x, y: r.y };
        let p2 = PointF { x: r.x, y: r.y + r.h.max(2.0) };
        let mut br: *mut c_void = null_mut();
        if GdipCreateLineBrush(&p1, &p2, c1, c2, 1, &mut br) == 0 {
            GdipFillRectangle(g, br, r.x, r.y, r.w, r.h);
            GdipDeleteBrush(br);
        }
    }
}

fn draw_radial_glow(g: *mut c_void, cx: f32, cy: f32, r: f32, center_col: u32) {
    unsafe {
        let mut path: *mut c_void = null_mut();
        if GdipCreatePath(0, &mut path) == 0 {
            GdipAddPathArc(path, cx - r, cy - r, r * 2.0, r * 2.0, 0.0, 360.0);
            GdipClosePathFigure(path);
            let mut br: *mut c_void = null_mut();
            if GdipCreatePathGradientFromPath(path, &mut br) == 0 {
                let cp = PointF { x: cx, y: cy };
                GdipSetPathGradientCenterPoint(br, &cp);
                GdipSetPathGradientCenterColor(br, center_col);
                let surround = [0x00000000_u32];
                let mut count = 1_i32;
                GdipSetPathGradientSurroundColorsWithCount(br, surround.as_ptr(), &mut count);
                GdipFillPath(g, br, path);
                GdipDeleteBrush(br);
            }
            GdipDeletePath(path);
        }
    }
}

fn draw_text(
    g: *mut c_void,
    text: &str,
    rect: RectF,
    size: f32,
    bold: bool,
    color: u32,
    h_align: i32,
    v_align: i32,
    single_line: bool,
) {
    if text.is_empty() {
        return;
    }
    let wtext = wide(text);
    let len = (wtext.len().saturating_sub(1)) as i32;
    let family_name = wide("Segoe UI");
    unsafe {
        let mut family: *mut c_void = null_mut();
        if GdipCreateFontFamilyFromName(family_name.as_ptr(), null_mut(), &mut family) != 0 {
            return;
        }
        let mut font: *mut c_void = null_mut();
        let style = if bold { 1 } else { 0 };
        if GdipCreateFont(family, size, style, 2, &mut font) == 0 {
            let mut fmt: *mut c_void = null_mut();
            if GdipCreateStringFormat(0, 0, &mut fmt) == 0 {
                GdipSetStringFormatAlign(fmt, h_align);
                GdipSetStringFormatLineAlign(fmt, v_align);
                GdipSetStringFormatTrimming(fmt, 3); // EllipsisCharacter
                if single_line {
                    GdipSetStringFormatFlags(fmt, 0x1000); // NoWrap
                }
                let mut br: *mut c_void = null_mut();
                if GdipCreateSolidFill(color, &mut br) == 0 {
                    GdipDrawString(g, wtext.as_ptr(), len, font, &rect, fmt, br);
                    GdipDeleteBrush(br);
                }
                GdipDeleteStringFormat(fmt);
            }
            GdipDeleteFont(font);
        }
        GdipDeleteFontFamily(family);
    }
}

fn measure_text_width(g: *mut c_void, text: &str, size: f32, bold: bool) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let wtext = wide(text);
    let len = (wtext.len().saturating_sub(1)) as i32;
    let family_name = wide("Segoe UI");
    let mut out_w = 0.0_f32;
    unsafe {
        let mut family: *mut c_void = null_mut();
        if GdipCreateFontFamilyFromName(family_name.as_ptr(), null_mut(), &mut family) != 0 {
            return 0.0;
        }
        let mut font: *mut c_void = null_mut();
        if GdipCreateFont(family, size, if bold { 1 } else { 0 }, 2, &mut font) == 0 {
            let mut fmt: *mut c_void = null_mut();
            if GdipCreateStringFormat(0, 0, &mut fmt) == 0 {
                GdipSetStringFormatFlags(fmt, 0x1000);
                let layout = RectF::new(0.0, 0.0, 2000.0, 100.0);
                let mut bbox = RectF::new(0.0, 0.0, 0.0, 0.0);
                let mut fitted = 0;
                let mut lines = 0;
                if GdipMeasureString(g, wtext.as_ptr(), len, font, &layout, fmt, &mut bbox, &mut fitted, &mut lines) == 0 {
                    out_w = bbox.w;
                }
                GdipDeleteStringFormat(fmt);
            }
            GdipDeleteFont(font);
        }
        GdipDeleteFontFamily(family);
    }
    out_w
}

// ---------------------------------------------------------------------------
// Tray Icon & Context Menu
// ---------------------------------------------------------------------------

unsafe fn create_tray_icon() -> HICON {
    let sz = 16_i32;
    let mut pixels = vec![0u32; (sz * sz) as usize];
    let c = 7.5_f32;
    for y in 0..sz {
        for x in 0..sz {
            let dx = x as f32 - c;
            let dy = y as f32 - c;
            let d = (dx * dx + dy * dy).sqrt();
            if d <= 6.8 {
                let col = if d <= 3.6 {
                    argb(255, 251, 191, 36) // amber core
                } else {
                    argb(255, 18, 16, 20) // dark obsidian rim
                };
                pixels[(y * sz + x) as usize] = col;
            }
        }
    }
    let bmi = BITMAPINFO {
        bmi_header: BITMAPINFOHEADER {
            bi_size: size_of::<BITMAPINFOHEADER>() as u32,
            bi_width: sz,
            bi_height: -sz,
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: BI_RGB,
            bi_size_image: 0,
            bi_x_pels_per_meter: 0,
            bi_y_pels_per_meter: 0,
            bi_clr_used: 0,
            bi_clr_important: 0,
        },
        bmi_colors: [0],
    };
    let screen_dc = GetDC(null_mut());
    let mut bits: *mut c_void = null_mut();
    let hbm_color = CreateDIBSection(screen_dc, &bmi, 0, &mut bits, null_mut(), 0);
    if !hbm_color.is_null() && !bits.is_null() {
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u32, pixels.len());
    }
    let mask_bytes = vec![0u8; (sz * sz / 8) as usize];
    let hbm_mask = CreateBitmap(sz, sz, 1, 1, mask_bytes.as_ptr() as *const c_void);
    let info = ICONINFO {
        f_icon: 1,
        x_hotspot: 0,
        y_hotspot: 0,
        hbm_mask,
        hbm_color,
    };
    let icon = CreateIconIndirect(&info);
    if !hbm_color.is_null() {
        DeleteObject(hbm_color as *mut c_void);
    }
    if !hbm_mask.is_null() {
        DeleteObject(hbm_mask as *mut c_void);
    }
    ReleaseDC(null_mut(), screen_dc);
    icon
}

unsafe fn add_tray_icon(hwnd: HWND, hicon: HICON) {
    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cb_size = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hwnd = hwnd;
    nid.u_id = TRAY_ID;
    nid.u_flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.u_callback_message = WM_APP_TRAY;
    nid.h_icon = hicon;
    let tip = wide("Raven");
    for (i, ch) in tip.iter().enumerate().take(127) {
        nid.sz_tip[i] = *ch;
    }
    Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cb_size = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hwnd = hwnd;
    nid.u_id = TRAY_ID;
    Shell_NotifyIconW(NIM_DELETE, &nid);
}

unsafe fn show_tray_menu(hwnd: HWND) {
    APP.with(|cell| {
        if let Some(ref mut st) = *cell.borrow_mut() {
            st.in_menu = true;
        }
    });
    let menu = CreatePopupMenu();
    let s_open = wide("Open Raven");
    let s_settings = wide("Settings");
    let s_thoughts = wide("Toggle Thoughts");
    let s_quit = wide("Kill Raven");
    AppendMenuW(menu, MF_STRING, MENU_OPEN, s_open.as_ptr());
    AppendMenuW(menu, MF_STRING, MENU_SETTINGS, s_settings.as_ptr());
    AppendMenuW(menu, MF_STRING, MENU_THOUGHTS, s_thoughts.as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, MENU_QUIT, s_quit.as_ptr());

    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    TrackPopupMenu(menu, TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, null());
    DestroyMenu(menu);
    APP.with(|cell| {
        if let Some(ref mut st) = *cell.borrow_mut() {
            st.in_menu = false;
        }
    });
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn lo_word(l: isize) -> i16 {
    (l & 0xFFFF) as i16
}

fn hi_word(l: isize) -> i16 {
    ((l >> 16) & 0xFFFF) as i16
}

fn estimate_lines(s: &str, chars_per_line: usize) -> usize {
    let mut lines = 0usize;
    for part in s.split('\n') {
        lines += (part.chars().count() / chars_per_line.max(1)) + 1;
    }
    lines.max(1)
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

unsafe fn read_clipboard_text(hwnd: HWND) -> String {
    if OpenClipboard(hwnd) == 0 {
        return String::new();
    }
    let mut result = String::new();
    let handle = GetClipboardData(CF_UNICODETEXT);
    if !handle.is_null() {
        let ptr = GlobalLock(handle) as *const u16;
        if !ptr.is_null() {
            let mut len = 0usize;
            while *ptr.add(len) != 0 && len < 4096 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            result = String::from_utf16_lossy(slice);
            GlobalUnlock(handle);
        }
    }
    CloseClipboard();
    result
}

// ---------------------------------------------------------------------------
// Raw Win32 + GDI+ FFI Definitions (Zero Crates)
// ---------------------------------------------------------------------------

type HWND = *mut c_void;
type HINSTANCE = *mut c_void;
type HICON = *mut c_void;
type HCURSOR = *mut c_void;
type HBRUSH = *mut c_void;
type HMENU = *mut c_void;
type HDC = *mut c_void;
type HBITMAP = *mut c_void;
type HGDIOBJ = *mut c_void;
type WNDPROC = Option<unsafe extern "system" fn(HWND, u32, usize, isize) -> isize>;

const CS_VREDRAW: u32 = 0x0001;
const CS_HREDRAW: u32 = 0x0002;
const WS_POPUP: u32 = 0x8000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_LAYERED: u32 = 0x0008_0000;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

const SM_CXSCREEN: i32 = 0;
const IDC_ARROW: *const u16 = 32512 as *const u16;
const SW_HIDE: i32 = 0;
const SW_SHOWNOACTIVATE: i32 = 4;
const WA_INACTIVE: u32 = 0;

const WM_DESTROY: u32 = 0x0002;
const WM_ACTIVATE: u32 = 0x0006;
const WM_KEYDOWN: u32 = 0x0100;
const WM_CHAR: u32 = 0x0102;
const WM_COMMAND: u32 = 0x0111;
const WM_TIMER: u32 = 0x0113;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_MOUSELEAVE: u32 = 0x02A3;

const TME_LEAVE: u32 = 0x0000_0002;
const VK_ESCAPE: i32 = 0x1B;
const VK_SPACE: i32 = 0x20;
const VK_CONTROL: i32 = 0x11;
const VK_MENU: i32 = 0x12;

const BI_RGB: u32 = 0;
const AC_SRC_OVER: u8 = 0x00;
const AC_SRC_ALPHA: u8 = 0x01;
const ULW_ALPHA: u32 = 0x0000_0002;
const CF_UNICODETEXT: u32 = 13;

const NIM_ADD: u32 = 0x0000_0000;
const NIM_DELETE: u32 = 0x0000_0002;
const NIF_MESSAGE: u32 = 0x0000_0001;
const NIF_ICON: u32 = 0x0000_0002;
const NIF_TIP: u32 = 0x0000_0004;

const MF_STRING: u32 = 0x0000_0000;
const MF_SEPARATOR: u32 = 0x0000_0800;
const TPM_RIGHTBUTTON: u32 = 0x0002;
const TPM_BOTTOMALIGN: u32 = 0x0020;

#[repr(C)]
#[derive(Clone, Copy)]
struct POINT {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SIZE {
    cx: i32,
    cy: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PointF {
    x: f32,
    y: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RectF {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl RectF {
    const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
}

#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: u32,
    w_param: usize,
    l_param: isize,
    time: u32,
    pt: POINT,
}

#[repr(C)]
struct WNDCLASSEXW {
    cb_size: u32,
    style: u32,
    lpfn_wnd_proc: WNDPROC,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: HINSTANCE,
    h_icon: HICON,
    h_cursor: HCURSOR,
    h_br_background: HBRUSH,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
    h_icon_sm: HICON,
}

#[repr(C)]
struct BLENDFUNCTION {
    blend_op: u8,
    blend_flags: u8,
    source_constant_alpha: u8,
    alpha_format: u8,
}

#[repr(C)]
struct BITMAPINFOHEADER {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[repr(C)]
struct BITMAPINFO {
    bmi_header: BITMAPINFOHEADER,
    bmi_colors: [u32; 1],
}

#[repr(C)]
struct ICONINFO {
    f_icon: i32,
    x_hotspot: u32,
    y_hotspot: u32,
    hbm_mask: HBITMAP,
    hbm_color: HBITMAP,
}

#[repr(C)]
struct GUID {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C)]
struct NOTIFYICONDATAW {
    cb_size: u32,
    hwnd: HWND,
    u_id: u32,
    u_flags: u32,
    u_callback_message: u32,
    h_icon: HICON,
    sz_tip: [u16; 128],
    dw_state: u32,
    dw_state_mask: u32,
    sz_info: [u16; 256],
    u_timeout_or_version: u32,
    sz_info_title: [u16; 64],
    dw_info_flags: u32,
    guid_item: GUID,
    h_balloon_icon: HICON,
}

#[repr(C)]
struct TRACKMOUSEEVENT {
    cb_size: u32,
    dw_flags: u32,
    hwnd_track: HWND,
    dw_hover_time: u32,
}

#[repr(C)]
struct GdiplusStartupInput {
    gdiplus_version: u32,
    debug_event_callback: *const c_void,
    suppress_background_thread: i32,
    suppress_external_codecs: i32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(module_name: *const u16) -> HINSTANCE;
    fn GlobalLock(h_mem: *mut c_void) -> *mut c_void;
    fn GlobalUnlock(h_mem: *mut c_void) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn SetProcessDPIAware() -> i32;
    fn RegisterClassExW(wc: *const WNDCLASSEXW) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class_name: *const u16,
        window_name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: HWND,
        menu: HMENU,
        instance: HINSTANCE,
        param: *mut c_void,
    ) -> HWND;
    fn DefWindowProcW(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize;
    fn GetMessageW(msg: *mut MSG, hwnd: HWND, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const MSG) -> i32;
    fn DispatchMessageW(msg: *const MSG) -> isize;
    fn PostMessageW(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> i32;
    fn PostQuitMessage(exit_code: i32);
    fn ShowWindow(hwnd: HWND, cmd: i32) -> i32;
    fn SetTimer(hwnd: HWND, id: usize, elapse: u32, func: Option<unsafe extern "system" fn(HWND, u32, usize, u32)>) -> usize;
    fn SetForegroundWindow(hwnd: HWND) -> i32;
    fn SetFocus(hwnd: HWND) -> HWND;
    fn GetSystemMetrics(index: i32) -> i32;
    fn LoadCursorW(inst: HINSTANCE, name: *const u16) -> HCURSOR;
    fn GetAsyncKeyState(vk: i32) -> i16;
    fn GetKeyState(vk: i32) -> i16;
    fn GetDC(hwnd: HWND) -> HDC;
    fn ReleaseDC(hwnd: HWND, hdc: HDC) -> i32;
    fn UpdateLayeredWindow(
        hwnd: HWND,
        hdc_dst: HDC,
        ppt_dst: *const POINT,
        psize: *const SIZE,
        hdc_src: HDC,
        ppt_src: *const POINT,
        cr_key: u32,
        pblend: *const BLENDFUNCTION,
        flags: u32,
    ) -> i32;
    fn TrackMouseEvent(tme: *mut TRACKMOUSEEVENT) -> i32;
    fn CreatePopupMenu() -> HMENU;
    fn AppendMenuW(menu: HMENU, flags: u32, id: usize, item: *const u16) -> i32;
    fn TrackPopupMenu(menu: HMENU, flags: u32, x: i32, y: i32, reserved: i32, hwnd: HWND, rect: *const c_void) -> i32;
    fn DestroyMenu(menu: HMENU) -> i32;
    fn GetCursorPos(pt: *mut POINT) -> i32;
    fn CreateIconIndirect(info: *const ICONINFO) -> HICON;
    fn DestroyIcon(icon: HICON) -> i32;
    fn OpenClipboard(hwnd: HWND) -> i32;
    fn CloseClipboard() -> i32;
    fn GetClipboardData(format: u32) -> *mut c_void;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: HDC) -> HDC;
    fn DeleteDC(hdc: HDC) -> i32;
    fn CreateDIBSection(
        hdc: HDC,
        bmi: *const BITMAPINFO,
        usage: u32,
        bits: *mut *mut c_void,
        section: *mut c_void,
        offset: u32,
    ) -> HBITMAP;
    fn CreateBitmap(w: i32, h: i32, planes: u32, bpp: u32, bits: *const c_void) -> HBITMAP;
    fn SelectObject(hdc: HDC, obj: HGDIOBJ) -> HGDIOBJ;
    fn DeleteObject(obj: HGDIOBJ) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconW(message: u32, data: *const NOTIFYICONDATAW) -> i32;
}

#[link(name = "gdiplus")]
extern "system" {
    fn GdiplusStartup(token: *mut usize, input: *const GdiplusStartupInput, output: *mut c_void) -> i32;
    fn GdiplusShutdown(token: usize);
    fn GdipCreateBitmapFromScan0(
        width: i32,
        height: i32,
        stride: i32,
        format: i32,
        scan0: *mut u8,
        bitmap: *mut *mut c_void,
    ) -> i32;
    fn GdipGetImageGraphicsContext(image: *mut c_void, graphics: *mut *mut c_void) -> i32;
    fn GdipDisposeImage(image: *mut c_void) -> i32;
    fn GdipDeleteGraphics(graphics: *mut c_void) -> i32;
    fn GdipSetSmoothingMode(graphics: *mut c_void, mode: i32) -> i32;
    fn GdipSetTextRenderingHint(graphics: *mut c_void, mode: i32) -> i32;
    fn GdipSetPixelOffsetMode(graphics: *mut c_void, mode: i32) -> i32;
    fn GdipGraphicsClear(graphics: *mut c_void, color: u32) -> i32;
    fn GdipSetClipPath(graphics: *mut c_void, path: *mut c_void, combine_mode: i32) -> i32;
    fn GdipResetClip(graphics: *mut c_void) -> i32;
    fn GdipCreatePath(fill_mode: i32, path: *mut *mut c_void) -> i32;
    fn GdipDeletePath(path: *mut c_void) -> i32;
    fn GdipAddPathLine(path: *mut c_void, x1: f32, y1: f32, x2: f32, y2: f32) -> i32;
    fn GdipAddPathArc(path: *mut c_void, x: f32, y: f32, w: f32, h: f32, start: f32, sweep: f32) -> i32;
    fn GdipClosePathFigure(path: *mut c_void) -> i32;
    fn GdipFillPath(graphics: *mut c_void, brush: *mut c_void, path: *mut c_void) -> i32;
    fn GdipDrawPath(graphics: *mut c_void, pen: *mut c_void, path: *mut c_void) -> i32;
    fn GdipFillEllipse(graphics: *mut c_void, brush: *mut c_void, x: f32, y: f32, w: f32, h: f32) -> i32;
    fn GdipDrawEllipse(graphics: *mut c_void, pen: *mut c_void, x: f32, y: f32, w: f32, h: f32) -> i32;
    fn GdipFillRectangle(graphics: *mut c_void, brush: *mut c_void, x: f32, y: f32, w: f32, h: f32) -> i32;
    fn GdipDrawLine(graphics: *mut c_void, pen: *mut c_void, x1: f32, y1: f32, x2: f32, y2: f32) -> i32;
    fn GdipDrawArc(graphics: *mut c_void, pen: *mut c_void, x: f32, y: f32, w: f32, h: f32, start: f32, sweep: f32) -> i32;
    fn GdipCreateSolidFill(color: u32, brush: *mut *mut c_void) -> i32;
    fn GdipCreateLineBrush(pt1: *const PointF, pt2: *const PointF, c1: u32, c2: u32, wrap: i32, brush: *mut *mut c_void) -> i32;
    fn GdipSetLinePresetBlend(brush: *mut c_void, blend: *const u32, positions: *const f32, count: i32) -> i32;
    fn GdipCreatePathGradientFromPath(path: *const c_void, brush: *mut *mut c_void) -> i32;
    fn GdipSetPathGradientCenterPoint(brush: *mut c_void, pt: *const PointF) -> i32;
    fn GdipSetPathGradientCenterColor(brush: *mut c_void, color: u32) -> i32;
    fn GdipSetPathGradientSurroundColorsWithCount(brush: *mut c_void, colors: *const u32, count: *mut i32) -> i32;
    fn GdipDeleteBrush(brush: *mut c_void) -> i32;
    fn GdipCreatePen1(color: u32, width: f32, unit: i32, pen: *mut *mut c_void) -> i32;
    fn GdipSetPenStartCap(pen: *mut c_void, cap: i32) -> i32;
    fn GdipSetPenEndCap(pen: *mut c_void, cap: i32) -> i32;
    fn GdipDeletePen(pen: *mut c_void) -> i32;
    fn GdipCreateFontFamilyFromName(name: *const u16, collection: *mut c_void, family: *mut *mut c_void) -> i32;
    fn GdipDeleteFontFamily(family: *mut c_void) -> i32;
    fn GdipCreateFont(family: *const c_void, em_size: f32, style: i32, unit: i32, font: *mut *mut c_void) -> i32;
    fn GdipDeleteFont(font: *mut c_void) -> i32;
    fn GdipCreateStringFormat(flags: i32, lang: u16, fmt: *mut *mut c_void) -> i32;
    fn GdipDeleteStringFormat(fmt: *mut c_void) -> i32;
    fn GdipSetStringFormatAlign(fmt: *mut c_void, align: i32) -> i32;
    fn GdipSetStringFormatLineAlign(fmt: *mut c_void, align: i32) -> i32;
    fn GdipSetStringFormatTrimming(fmt: *mut c_void, trimming: i32) -> i32;
    fn GdipSetStringFormatFlags(fmt: *mut c_void, flags: i32) -> i32;
    fn GdipDrawString(
        graphics: *mut c_void,
        string: *const u16,
        length: i32,
        font: *const c_void,
        layout_rect: *const RectF,
        string_format: *const c_void,
        brush: *const c_void,
    ) -> i32;
    fn GdipMeasureString(
        graphics: *mut c_void,
        string: *const u16,
        length: i32,
        font: *const c_void,
        layout_rect: *const RectF,
        string_format: *const c_void,
        bounding_box: *mut RectF,
        codepoints_fitted: *mut i32,
        lines_filled: *mut i32,
    ) -> i32;
}
