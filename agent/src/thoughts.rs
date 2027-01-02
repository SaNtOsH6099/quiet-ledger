//! Thought blocks: one block at a time, typewriter writing,
//! hold, fade away, next block. Never hinders: click-through,
//! no focus steal, queued in order.
use std::collections::VecDeque;
use std::sync::Mutex;

pub struct ThoughtQueue { queue: VecDeque<String>, current: Option<String> }
impl ThoughtQueue {
    pub fn new() -> Self { Self { queue: VecDeque::new(), current: None } }
    pub fn push(&mut self, text: &str) {
        for block in chunk(text) { self.queue.push_back(block); }
    }
    pub fn next_block(&mut self) -> Option<String> {
        self.current = self.queue.pop_front();
        self.current.clone()
    }
    pub fn pending(&self) -> usize { self.queue.len() }
}

/// Split a reply into readable blocks: sentences first, then length.
pub fn chunk(text: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut cur = String::new();
    for sentence in text.split_inclusive(['.', '!', '?', '\n']) {
        let s = sentence.trim();
        if s.is_empty() { continue; }
        if cur.len() + s.len() > 140 && !cur.is_empty() {
            blocks.push(cur.trim().to_string());
            cur = String::new();
        }
        cur.push_str(s); cur.push(' ');
        while cur.len() > 180 {
            let cut = cur[..180].rfind(' ').unwrap_or(180);
            blocks.push(cur[..cut].trim().to_string());
            cur = cur[cut..].trim_start().to_string();
        }
    }
    if !cur.trim().is_empty() { blocks.push(cur.trim().to_string()); }
    if blocks.is_empty() && !text.trim().is_empty() { blocks.push(text.trim().to_string()); }
    blocks
}

/// Animation timing for one block (milliseconds).
pub struct Timing { pub write_ms: u64, pub hold_ms: u64, pub fade_ms: u64 }
pub fn timing(block: &str) -> Timing {
    let chars = block.chars().count() as u64;
    Timing {
        write_ms: (chars * 18).clamp(350, 3200),   // smooth typewriter
        hold_ms: (900 + chars * 28).clamp(1400, 5200),
        fade_ms: 650,
    }
}

static QUEUE: Mutex<Option<ThoughtQueue>> = Mutex::new(None);
pub fn push(text: &str) {
    let mut g = QUEUE.lock().unwrap();
    g.get_or_insert_with(ThoughtQueue::new).push(text);
}
pub fn next_block() -> Option<String> {
    let mut g = QUEUE.lock().unwrap();
    g.get_or_insert_with(ThoughtQueue::new).next_block()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn chunks_sentences() {
        let b = chunk("First thought here. Second one follows! Third?");
        assert_eq!(b.len(), 1);
        let long = "word ".repeat(80);
        assert!(chunk(&long).len() >= 2);
        assert!(chunk("").is_empty());
    }
    #[test] fn queue_order() {
        let mut q = ThoughtQueue::new();
        q.push("Hello there.");
        q.push("Next block.");
        assert!(q.next_block().unwrap().contains("Hello"));
        assert!(q.next_block().unwrap().contains("Next"));
        assert!(q.next_block().is_none());
    }
    #[test] fn timing_bounds() {
        let t = timing("hi");
        assert!(t.write_ms >= 350 && t.fade_ms == 650);
        let t2 = timing(&"x".repeat(500));
        assert!(t2.write_ms <= 3200 && t2.hold_ms <= 5200);
    }
}
