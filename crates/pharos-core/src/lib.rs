pub mod app_lock;
pub mod config;
pub mod config_io;
pub mod docker;
pub mod health;
pub mod models;
pub mod prometheus;
pub mod ssh;
pub mod update_check;
pub mod update_package;
pub mod window_geometry;

/// Seconds since the Unix epoch (0 when the clock is set before 1970).
pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
