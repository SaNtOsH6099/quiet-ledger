//! Brain: Decision 2 gate, Helium answers, Antigravity background,
//! quota + 95/100 backup transfer, checkpoints. HTTPS via curl.exe
//! (ships with Windows) so the binary stays tiny with zero crates.
use crate::core::{gate as local_gate, parse_command, safe_calculate, Command, Gate, LoopBreaker};
use std::fs;
use std::path::PathBuf;
use std::process::Command as Proc;
#[cfg(windows)] use std::os::windows::process::CommandExt;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone)]
pub struct Settings {
    pub foreground_key: String,
    pub backup_key: String,
    pub voice: bool,
    pub thoughts: bool,
    pub confirm_risky: bool,
    pub live_model: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self { foreground_key: std::env::var("GEMINI_API_KEY").unwrap_or_default(),
               backup_key: std::env::var("GEMINI_BACKUP_KEY").unwrap_or_default(),
               voice: true, thoughts: true, confirm_risky: true,
               live_model: "gemini-3.1-flash-live-preview".into() }
    }
}
pub fn data_dir() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    let d = PathBuf::from(base).join("Raven");
    let _ = fs::create_dir_all(&d);
    d
}
pub fn load_settings() -> Settings {
    let mut s = Settings::default();
    if let Ok(text) = fs::read_to_string(data_dir().join("settings.txt")) {
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=') {
                match k.trim() {
                    "foreground_key" if !v.trim().is_empty() => s.foreground_key = v.trim().into(),
                    "backup_key" if !v.trim().is_empty() => s.backup_key = v.trim().into(),
                    "voice" => s.voice = v.trim() == "true",
                    "thoughts" => s.thoughts = v.trim() == "true",
                    "confirm_risky" => s.confirm_risky = v.trim() == "true",
                    "live_model" if !v.trim().is_empty() => s.live_model = v.trim().into(),
                    _ => {}
                }
            }
        }
    }
    s
}
pub fn save_settings(s: &Settings) {
    let _ = fs::write(data_dir().join("settings.txt"), format!(
        "foreground_key={}\nbackup_key={}\nvoice={}\nthoughts={}\nconfirm_risky={}\nlive_model={}\n",
        s.foreground_key, s.backup_key, s.voice, s.thoughts, s.confirm_risky, s.live_model));
}

fn today() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() / 86400 }
pub fn quota_count(name: &str) -> u32 {
    let p = data_dir().join(format!("quota-{}-{}.txt", name, today()));
    fs::read_to_string(p).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0)
}
fn quota_bump(name: &str) -> u32 {
    let n = quota_count(name) + 1;
    let _ = fs::write(data_dir().join(format!("quota-{}-{}.txt", name, today())), n.to_string());
    n
}
pub fn checkpoint(task: &str, state: &str, data: &str) {
    let _ = fs::write(data_dir().join(format!("task-{}.txt", task)),
                      format!("state={}\n{}", state, data));
}
pub fn read_checkpoint(task: &str) -> String {
    fs::read_to_string(data_dir().join(format!("task-{}.txt", task))).unwrap_or_default()
}

fn json_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
}
fn https_post(url: &str, body: &str, timeout_s: u32) -> Result<String, String> {
    let mut cmd = Proc::new("curl");
    #[cfg(windows)] cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    let out = cmd
        .args(["-s", "-m", &timeout_s.to_string(), "-X", "POST", url,
               "-H", "Content-Type: application/json", "--data-binary", body])
        .output().map_err(|e| format!("curl failed: {}", e))?;
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}
fn extract_text(json: &str) -> String {
    // Pull every "text": "..." value, unescape basics. Good enough for replies.
    let mut out = String::new();
    let mut rest = json;
    while let Some(i) = rest.find("\"text\"") {
        rest = &rest[i + 6..];
        if let Some(j) = rest.find('"') {
            let after = &rest[j + 1..];
            let mut val = String::new();
            let mut chars = after.chars();
            while let Some(c) = chars.next() {
                if c == '\\' { match chars.next() { Some('n') => val.push('\n'),
                    Some(other) => val.push(other), None => {} } }
                else if c == '"' { break; } else { val.push(c); }
            }
            if !val.is_empty() { out.push_str(&val); out.push('\n'); }
            rest = after;
        } else { break; }
    }
    out.trim().to_string()
}

pub fn decision2(s: &Settings, command: &str) -> Option<Gate> {
    if s.foreground_key.is_empty() { return None; }
    let body = format!(r#"{{"model":"gemini-decision-2","input":"{}","questions":{{"needs_confirmation":{{"type":"noul","instructions":"Must the agent ask the owner before acting?"}},"route":{{"type":"choice","instructions":"Where should this run?","criteria":{{"live":"instant foreground action","background":"long background task","chat":"just answer"}}}},"risk":{{"type":"score","instructions":"Risk level","criteria":["safe","minor","confirm first","dangerous"]}}}}}}"#,
        json_escape(command));
    let url = format!("https://generativelanguage.googleapis.com/v1beta/decisions?key={}", s.foreground_key);
    let resp = https_post(&url, &body, 15).ok()?;
    let noul = find_number(&resp, "\"noul\"")?;
    let risk = find_number(&resp, "\"score\"").unwrap_or(0.0) as f32;
    // Route comes from local gate only. Decision 2 response echoes the
    // criteria words, so substring routing always picked "background".
    let route = local_gate(command).route;
    Some(Gate { route, risk, confirm: noul > 0.5, confidence: 0.9 })
}
fn find_number(json: &str, key: &str) -> Option<f64> {
    let i = json.find(key)? + key.len();
    let rest = &json[i..];
    let start = rest.find(|c: char| c.is_ascii_digit() || c == '-')?;
    let num: String = rest[start..].chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect();
    num.parse().ok()
}

pub fn antigravity(s: &Settings, task: &str, goal: &str) -> String {
    let which = crate::core::pick_key(quota_count("primary"), !s.backup_key.is_empty());
    let key = if which == "backup" { &s.backup_key } else { &s.foreground_key };
    if key.is_empty() {
        checkpoint(task, "parked", "no Gemini key set");
        return "Background brain needs a Gemini key in Settings.".into();
    }
    let prior = read_checkpoint(task);
    let context = if which == "backup" && !prior.is_empty() {
        format!("\nResuming from checkpoint: {}", &prior[..prior.len().min(2000)])
    } else { String::new() };
    checkpoint(task, "running", &format!("key={} goal={}", which, goal));
    quota_bump(which);
    let body = format!(r#"{{"agent":"antigravity-preview-latest","input":"{}","environment":"remote","agent_config":{{"type":"antigravity","model":"gemini-helium"}}}}"#,
        json_escape(&format!("{}{}", goal, context)));
    let url = format!("https://generativelanguage.googleapis.com/v1beta/interactions?key={}", key);
    match https_post(&url, &body, 600) {
        Ok(resp) => {
            let text = extract_text(&resp);
            let text = if text.is_empty() { resp.chars().take(2000).collect() } else { text };
            checkpoint(task, "done", &text);
            text.chars().take(2000).collect()
        }
        Err(e) => { checkpoint(task, "parked", &e);
                    format!("Background task parked, not stuck: {}", e) }
    }
}

fn direct_answer(s: &Settings, command: &str) -> String {
    if s.foreground_key.is_empty() {
        return "I heard you. Add your Gemini key in Settings (gear icon) for full answers, or ask me to click, open, calculate, note, or research.".into();
    }
    let body = format!(r#"{{"contents":[{{"parts":[{{"text":"You are Raven, a concise personal agent. Answer briefly: {}"}}]}}]}}"#,
        json_escape(command));
    let url = format!("https://generativelanguage.googleapis.com/v1beta/models/gemini-3.1-flash-lite:generateContent?key={}", s.foreground_key);
    match https_post(&url, &body, 60) {
        Ok(resp) => { let t = extract_text(&resp);
                      if !t.is_empty() { t }
                      else if resp.contains("\"error\"") {
                          format!("Gemini key/API error: {}",
                              resp.chars().take(300).collect::<String>())
                      } else { "Brain gave an empty answer, parked.".into() } }
        Err(e) => format!("Brain unreachable, parked not stuck: {}", e),
    }
}

pub enum Outcome {
    Reply(String),
    Confirm(String),          // original command, needs yes
    Desktop(Command, String), // daemon executes click/open/delete
    Background(String),       // task id, daemon polls
}

static BREAKER: Mutex<Option<LoopBreaker>> = Mutex::new(None);

pub fn handle(s: &Settings, command: &str, confirmed: bool) -> Outcome {
    let command = command.trim();
    if command.is_empty() { return Outcome::Reply("Say something and I will act.".into()); }
    let local = local_gate(command);
    // Confirmation ONLY for genuinely risky actions. Decision 2's noul
    // fires on harmless chat ("hello"), so it can never confirm alone:
    // local risky detection must agree.
    // Instant path: chat and safe local commands never wait on Decision 2.
    let g = if !local.confirm && local.route != "background" {
        local
    } else { match decision2(s, command) {
        Some(d) => Gate { route: local.route.clone(), risk: local.risk,
                          confirm: local.confirm && (d.confirm || d.risk >= 1.4),
                          confidence: d.confidence },
        None => local,
    } };
    if s.confirm_risky && g.confirm && !confirmed {
        return Outcome::Confirm(command.to_string());
    }
    if g.route == "background" {
        let task = format!("{}", SystemTime::now().duration_since(UNIX_EPOCH)
                           .unwrap_or_default().as_millis());
        checkpoint(&task, "queued", command);
        let (s2, t2, goal) = (Settings { foreground_key: s.foreground_key.clone(),
            backup_key: s.backup_key.clone(), voice: s.voice, thoughts: s.thoughts,
            confirm_risky: s.confirm_risky, live_model: s.live_model.clone() },
            task.clone(), command.to_string());
        std::thread::spawn(move || { antigravity(&s2, &t2, &goal); });
        return Outcome::Background(task);
    }
    let parsed = parse_command(command);
    let reply = match &parsed {
        Command::Click(_) | Command::Open(_) | Command::Delete(_) => {
            return Outcome::Desktop(parsed, format!("{:?}", g.route));
        }
        Command::Time => {
            let secs = SystemTime::now().duration_since(UNIX_EPOCH)
                .unwrap_or_default().as_secs();
            format!("It is {:02}:{:02} UTC. (Local clock shows on your taskbar.)",
                    (secs / 3600) % 24, (secs / 60) % 60)
        }
        Command::Calculate(expr) => match safe_calculate(expr) {
            Ok(v) => format!("{} = {}", expr, v),
            Err(_) => "I could not calculate that safely.".into(),
        },
        Command::Note(text) => {
            let p = data_dir().join("notes.txt");
            let mut old = fs::read_to_string(&p).unwrap_or_default();
            old.push_str(text); old.push('\n');
            let _ = fs::write(p, old);
            "Noted.".into()
        }
        Command::Chat(text) => direct_answer(s, text),
    };
    let mut guard = BREAKER.lock().unwrap();
    let breaker = guard.get_or_insert_with(|| LoopBreaker::new(2));
    if breaker.check(&format!("{}|{}", command, reply)) {
        Outcome::Reply(reply)
    } else {
        Outcome::Reply("That keeps repeating, so I parked it. Tell me a different way.".into())
    }
}

pub fn test_key(key: &str) -> String {
    // Only checks the models list (no generation, no Helium ping):
    // verifies the key works and the Live model is available on it.
    if key.trim().is_empty() { return "No key entered.".into(); }
    let url = format!("https://generativelanguage.googleapis.com/v1beta/models?key={}&pageSize=200", key.trim());
    let mut cmd = Proc::new("curl");
    #[cfg(windows)] cmd.creation_flags(0x08000000);
    match cmd.args(["-s", "-m", "20", &url]).output() {
        Ok(out) => {
            let resp = String::from_utf8_lossy(&out.stdout).to_string();
            if resp.contains("\"error\"") {
                format!("Key rejected: {}", resp.chars().take(260).collect::<String>())
            } else if resp.contains("live") {
                let count = resp.matches("\"name\"").count();
                format!("Key works. {} models listed, Live models available.", count)
            } else if resp.contains("\"models\"") {
                "Key works, but no Live model listed on this key.".into()
            } else {
                format!("Key test unclear: {}", resp.chars().take(260).collect::<String>())
            }
        }
        Err(e) => format!("Key test unreachable: {}", e),
    }
}
