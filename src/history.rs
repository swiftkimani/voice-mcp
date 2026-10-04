//! Append-only log of everything heard and done, for debugging misheard phrases.

use std::io::Write;

use crate::config;

pub fn log(tool: &str, heard: &str, action: &str) {
    let line = format!(
        "{}\t{}\t{}\t{}\n",
        chrono_like_now(),
        tool,
        heard.replace('\n', " "),
        action.replace('\n', " | ")
    );
    if let Some(parent) = config::log_path().parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(config::log_path())
    {
        let _ = f.write_all(line.as_bytes());
    }
}

/// Seconds since the Unix epoch, without pulling in a date crate.
fn chrono_like_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    secs.to_string()
}
