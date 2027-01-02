#![cfg_attr(windows, windows_subsystem = "windows")]
//! Raven — personal agent application (Rust, zero crates).
//! Windows: island app with tray activate/kill, settings gear,
//! text field, hold-key wake, lightning strike.
//! Other OS: command-line mode for testing the brain.
mod brain;
mod core;
mod thoughts;
#[cfg(windows)]
mod win;

fn main() {
    #[cfg(windows)]
    {
        win::run();
    }
    #[cfg(not(windows))]
    {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let s = brain::load_settings();
        if args.is_empty() {
            println!("Raven (Rust). Usage: raven \"click Save\" | raven \"what is 42*17\"");
            println!("Windows build is the full island application.");
            return;
        }
        match brain::handle(&s, &args.join(" "), false) {
            brain::Outcome::Reply(r) => println!("{}", r),
            brain::Outcome::Confirm(c) => println!("Confirm first: {}", c),
            brain::Outcome::Desktop(cmd, _) => println!("Desktop action: {:?}", cmd),
            brain::Outcome::Background(t) => println!("Background task {}", t),
        }
    }
}
