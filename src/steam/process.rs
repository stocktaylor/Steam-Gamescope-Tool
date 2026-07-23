use std::fs;

/// Behind a trait so tests can inject "Steam is running" / "is not running"
/// without needing a real Steam process (README §8.4).
pub trait SteamProcessCheck {
    fn is_steam_running(&self) -> bool;
}

/// Real implementation: scans `/proc/*/comm` for a `steam` process.
/// Steam holds `localconfig.vdf` in memory and rewrites it on exit, so edits
/// made while it's running can be silently lost (README §3) — this backs the
/// warning banner shown before a save.
pub struct ProcProcessCheck;

impl SteamProcessCheck for ProcProcessCheck {
    fn is_steam_running(&self) -> bool {
        let Ok(entries) = fs::read_dir("/proc") else {
            return false;
        };
        for entry in entries.flatten() {
            let is_pid_dir = entry
                .file_name()
                .to_string_lossy()
                .chars()
                .all(|c| c.is_ascii_digit());
            if !is_pid_dir {
                continue;
            }
            if let Ok(comm) = fs::read_to_string(entry.path().join("comm")) {
                if comm.trim() == "steam" {
                    return true;
                }
            }
        }
        false
    }
}

#[cfg(test)]
pub struct FakeProcessCheck(pub bool);

#[cfg(test)]
impl SteamProcessCheck for FakeProcessCheck {
    fn is_steam_running(&self) -> bool {
        self.0
    }
}
