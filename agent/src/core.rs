//! Raven core rules: gate, placement, loop breaker, parsing, quota.
//! Pure logic, unit-tested on every platform.

#[derive(Debug, Clone, PartialEq)]
pub struct Gate { pub route: String, pub risk: f32, pub confirm: bool, pub confidence: f32 }

const RISKY: &[&str] = &["delete","remove permanently","format","send","post","pay","buy","transfer","password","otp"];
const SAFE: &[&str] = &["open","show","what","time","calculate","note","search","click","move","drag","save","close","volume"];

pub fn gate(command: &str) -> Gate {
    let c = command.to_lowercase();
    let c = c.trim();
    if c.is_empty() { return Gate{route:"chat".into(),risk:0.0,confirm:false,confidence:0.99}; }
    // Risky only as the action itself: "note buy milk" / "what is a password"
    // must not confirm. Action = starts with risky verb, or "please <verb>".
    let action = c.strip_prefix("please ").unwrap_or(c);
    let risky = if action.starts_with("note ") || action.starts_with("calculate ")
        || action.starts_with("what") || action.starts_with("how")
        || action.starts_with("explain") || action.starts_with("translate") {
        0.0
    } else {
        RISKY.iter().filter(|w| action.starts_with(**w)).count() as f32
    };
    let safe = SAFE.iter().filter(|w| c.contains(**w)).count();
    let risk = (risky * 1.4 + if safe == 0 { 0.3 } else { 0.0 }).min(3.0);
    let route = if ["research","render","batch","analyse","analyze","write a script"].iter().any(|w| c.contains(w)) {
        "background"
    } else if safe > 0 || risky > 0.0 { "live" } else { "chat" };
    Gate { route: route.into(), risk, confirm: risk >= 1.4,
           confidence: if safe > 0 || risky > 0.0 { 0.9 } else { 0.55 } }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command { Click(String), Open(String), Time, Calculate(String),
                   Note(String), Delete(String), Chat(String) }

pub fn parse_command(command: &str) -> Command {
    let c = command.to_lowercase();
    let c = c.trim();
    if let Some(rest) = c.strip_prefix("click ") {
        return Command::Click(rest.trim_start_matches("the ").trim().to_string());
    }
    if let Some(rest) = c.strip_prefix("open ") { return Command::Open(rest.trim().to_string()); }
    if c.contains("time") && c.len() < 30 { return Command::Time; }
    for p in ["calculate ", "what is "] {
        if let Some(rest) = c.strip_prefix(p) {
            let expr: String = rest.chars().take_while(|ch| "0123456789.+-*/() ".contains(*ch)).collect();
            if !expr.trim().is_empty() { return Command::Calculate(expr.trim().to_string()); }
        }
    }
    if let Some(rest) = c.strip_prefix("note ") { return Command::Note(rest.trim().to_string()); }
    if c.contains("delete") || c.contains("remove") { return Command::Delete(c.to_string()); }
    Command::Chat(command.to_string())
}

/// Tiny safe arithmetic evaluator: numbers + - * / ( ) only.
pub fn safe_calculate(expr: &str) -> Result<f64, String> {
    if expr.is_empty() || !expr.chars().all(|c| "0123456789.+-*/() ".contains(c)) {
        return Err("only numbers and + - * / ( ) allowed".into());
    }
    let toks: Vec<char> = expr.chars().filter(|c| !c.is_whitespace()).collect();
    let mut pos = 0usize;
    fn parse_expr(t: &[char], p: &mut usize) -> Result<f64, String> {
        let mut v = parse_term(t, p)?;
        while *p < t.len() && (t[*p] == '+' || t[*p] == '-') {
            let op = t[*p]; *p += 1;
            let r = parse_term(t, p)?;
            v = if op == '+' { v + r } else { v - r };
        }
        Ok(v)
    }
    fn parse_term(t: &[char], p: &mut usize) -> Result<f64, String> {
        let mut v = parse_factor(t, p)?;
        while *p < t.len() && (t[*p] == '*' || t[*p] == '/') {
            let op = t[*p]; *p += 1;
            let r = parse_factor(t, p)?;
            if op == '/' && r == 0.0 { return Err("divide by zero".into()); }
            v = if op == '*' { v * r } else { v / r };
        }
        Ok(v)
    }
    fn parse_factor(t: &[char], p: &mut usize) -> Result<f64, String> {
        if *p >= t.len() { return Err("unexpected end".into()); }
        if t[*p] == '(' { *p += 1; let v = parse_expr(t, p)?;
            if *p >= t.len() || t[*p] != ')' { return Err("missing )".into()); }
            *p += 1; return Ok(v); }
        if t[*p] == '-' { *p += 1; return Ok(-parse_factor(t, p)?); }
        let start = *p;
        while *p < t.len() && (t[*p].is_ascii_digit() || t[*p] == '.') { *p += 1; }
        if start == *p { return Err("expected number".into()); }
        t[start..*p].iter().collect::<String>().parse::<f64>().map_err(|e| e.to_string())
    }
    let v = parse_expr(&toks, &mut pos)?;
    if pos != toks.len() { return Err("trailing characters".into()); }
    Ok(v)
}

pub fn safest_mount(screen_w: i32, screen_h: i32, obstacles: &[(i32,i32,i32,i32)],
                    iw: i32, ih: i32) -> (i32, i32) {
    let mut best = (screen_w/2 - iw/2, 6);
    let mut best_score = i64::MIN;
    for t in [0.08f32, 0.25, 0.5, 0.75, 0.92] {
        for (x, y) in [((screen_w as f32*t) as i32 - iw/2, 6),
                       ((screen_w as f32*t) as i32 - iw/2, screen_h - ih - 6),
                       (6, (screen_h as f32*t) as i32 - ih/2),
                       (screen_w - iw - 6, (screen_h as f32*t) as i32 - ih/2)] {
            let x = x.clamp(4, (screen_w - iw - 4).max(4));
            let y = y.clamp(4, (screen_h - ih - 4).max(4));
            let mut overlap: i64 = 0;
            for &(ox, oy, ow, oh) in obstacles {
                let ix = ((x+iw).min(ox+ow) - x.max(ox)).max(0) as i64;
                let iy = ((y+ih).min(oy+oh) - y.max(oy)).max(0) as i64;
                overlap += ix * iy;
            }
            if -overlap > best_score { best_score = -overlap; best = (x, y); }
        }
    }
    best
}

pub struct LoopBreaker { limit: u32, seen: Vec<(String, u32)> }
impl LoopBreaker {
    pub fn new(limit: u32) -> Self { Self { limit, seen: Vec::new() } }
    pub fn check(&mut self, key: &str) -> bool {
        for (k, n) in &mut self.seen {
            if k == key { *n += 1; return *n <= self.limit; }
        }
        self.seen.push((key.to_string(), 1));
        true
    }
}

pub const TRANSFER_AT: u32 = 95;
/// Which Antigravity key today: primary below 95, backup at/after 95.
pub fn pick_key(primary_today: u32, has_backup: bool) -> &'static str {
    if primary_today >= TRANSFER_AT && has_backup { "backup" } else { "primary" }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn gate_safe_and_risky() {
        assert!(!gate("click Save").confirm);
        assert!(gate("delete old folder permanently").confirm);
        assert_eq!(gate("research this").route, "background");
        assert_eq!(gate("").risk, 0.0);
    }
    #[test] fn parse_and_calc() {
        assert_eq!(parse_command("click the Save"), Command::Click("save".into()));
        assert_eq!(parse_command("open Chrome"), Command::Open("chrome".into()));
        assert_eq!(safe_calculate("42 * 17").unwrap(), 714.0);
        assert_eq!(safe_calculate("(2+3)*4").unwrap(), 20.0);
        assert!(safe_calculate("os.system(1)").is_err());
        assert!(safe_calculate("1/0").is_err());
    }
    #[test] fn mount_avoids_obstacle() {
        let (_, y) = safest_mount(1200, 800, &[(0,0,1200,200)], 170, 86);
        assert!(y > 100);
    }
    #[test] fn loop_breaker_stops() {
        let mut b = LoopBreaker::new(2);
        assert!(b.check("a")); assert!(b.check("a")); assert!(!b.check("a"));
    }
    #[test] fn quota_transfer() {
        assert_eq!(pick_key(94, true), "primary");
        assert_eq!(pick_key(95, true), "backup");
        assert_eq!(pick_key(99, false), "primary");
    }
}
