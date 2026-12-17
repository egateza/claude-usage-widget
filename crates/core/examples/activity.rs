//! Dev tool: prints what the widget sees in the Claude Code transcripts.
//! `cargo run -p cuw-core --example activity`

use cuw_core::activity::ActivityScanner;
use cuw_core::aggregate::ONLINE_MS;

fn main() {
    let dir = cuw_core::paths::claude_config_dir()
        .expect("home directory")
        .join("projects");
    let mut scanner = ActivityScanner::default();
    for pass in ["first scan", "second scan"] {
        let started = std::time::Instant::now();
        let activity = scanner.scan(&dir, cuw_core::now_ms(), ONLINE_MS);
        println!("{pass}: {:?}", started.elapsed());
        if pass == "second scan" {
            println!("last activity: {:?}", activity.last_activity);
            for s in &activity.sessions {
                println!(
                    "active: {:?} {:?} {}",
                    s.entrypoint, s.project, s.session_id
                );
            }
            println!("limit hits: {:?}", activity.limit_hits);
        }
    }
}
