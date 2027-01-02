# Raven — Personal Agent Application (Rust)

One small Rust application. No Python. No extra packages.
She sleeps as a closed cat eye at the top edge of your screen.
Click her, the island opens: avatar, **settings gear icon beside the
avatar**, text field, Send button. Hold Ctrl+Alt+Space to wake her.
Tray icon (bottom-right) lets you **Activate, Sleep, open Settings,
or Kill Raven anytime**.

## Talk back, or mute + thoughts

- **Voice ON:** she talks back out loud.
- **Muted:** she writes her thoughts instead — one text block under
  the island writes itself smoothly, holds, fades away, then the
  next block comes. Click-through, never steals focus, never blocks
  your clicks or work.
- Switch anytime in Settings (gear icon): **Voice ON/MUTED** and
  **Thoughts text ON/OFF** buttons.

## Install and run (Windows)

Option A — ready app (if `raven.exe` is in the zip):
1. Unzip anywhere, for example `C:\Raven`.
2. Double-click `raven.exe`. She appears at the top edge, eye closed.
3. Click her → gear icon → paste your Gemini keys → Save settings.

Option B — build it yourself (2 minutes):
1. Install Rust from rustup.rs (default options).
2. In this folder run: `cargo build --release`
3. Run: `target\release\raven.exe`

Keys: foreground key = Live/Decision 2/answers. Backup key = only
for background transfer at 95 of 100 daily uses. Keys stay on your
laptop in `AppData\Raven\settings.txt`. Never share them.

No key yet? Typing, clicking, opening, calculate, notes, time, and
the safety gate still work. Smart answers and background research
need the key.

## Use her

- **Click the eye** — island opens with text field + settings gear.
- **Type + Enter** (or Send) — `click Save`, `open Downloads`,
  `what is 42 * 17`, `note check render`, `research the Watcher house`.
- **Hold Ctrl+Alt+Space** — wake her.
- **Esc** — close the island, eye sleeps.
- **Right-click eye or tray icon** — Activate / Sleep / Settings / Kill.
- **Kill anytime** — tray menu, settings window button, or right-click.

## What she does

- Lightning bolt strikes the target before clicking it.
- Risky commands (delete/send/post/pay) ask for confirmation first.
  Gemini Decision 2 checks every command when a key is set.
- Long work runs in the background (Antigravity, Helium brain) with
  checkpoints; at 95/100 daily uses it moves to your backup key and
  resumes from the checkpoint, not from zero.
- Same failed action cannot loop forever — she parks and tells you.
- Thoughts text blocks queue in order, one at a time, fade smoothly.

## Tests

```
cargo test --release
```

8 tests: gate, parsing, calculator, placement, loop breaker,
quota transfer, thought chunking/queue/timing. All should pass.
Windows code is cross-checked with:
`cargo check --release --target x86_64-pc-windows-gnu`

## Honest limits

- Built and tested on Linux; Windows application code cross-compiles
  clean, but the island/tray/voice get proven on your laptop run.
  Send me any error and I fix it.
- Voice replies use Windows speech. Full Gemini Live conversation
  (barge-in) is the next stage; hold-key wake + typed commands +
  spoken replies work now.
- Clicking finds windows/buttons by visible name. Canvas/game UIs
  with no names will park and tell you, never misclick blindly.

## Files

- `src/main.rs` — entry point
- `src/win.rs` — Windows application: island, eye, gear, tray, bolt, thoughts overlay
- `src/brain.rs` — Decision 2, answers, Antigravity, quota, checkpoints, settings
- `src/core.rs` — gate, placement, loop breaker, calculator
- `src/thoughts.rs` — thought blocks, queue, animation timing
- `assets/eye-open.bmp`, `assets/eye-closed.bmp` — her eye (embedded in the exe)
- `Cargo.toml` — zero dependencies, size-optimised release
