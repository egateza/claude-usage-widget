//! Dev tool: daily statistics from the real transcripts.
//! `cargo run -p cuw-core --example stats --release`

use std::time::Instant;

use cuw_core::stats::StatsScanner;

fn main() {
    let Some(dir) = cuw_core::paths::claude_config_dir().map(|d| d.join("projects")) else {
        eprintln!("no Claude config dir");
        return;
    };
    let mut scanner = StatsScanner::default();
    let t = Instant::now();
    scanner.scan(&dir, cuw_core::now_ms());
    println!("first scan: {:?}", t.elapsed());
    let t = Instant::now();
    scanner.scan(&dir, cuw_core::now_ms());
    println!("second scan: {:?}", t.elapsed());
    let snap = scanner.snapshot(cuw_core::now_ms());
    println!("{}", serde_json::to_string_pretty(&snap).unwrap());
}
