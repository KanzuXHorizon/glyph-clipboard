use std::fs;
use std::path::Path;

/// Snapshot of the original Windows Clipboard History registry state before takeover.
/// Tracks `None` when a value was originally absent so restore removes it instead of
/// blindly writing a hardcoded `1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakeoverSnapshot {
    pub enable_clipboard_history: Option<u32>,
    pub captured_at_ms: i64,
}

impl TakeoverSnapshot {
    pub fn serialize(&self) -> String {
        let val = match self.enable_clipboard_history {
            Some(v) => v.to_string(),
            None => "ABSENT".to_string(),
        };
        format!("enable_clipboard_history={val}\ncaptured_at_ms={}\n", self.captured_at_ms)
    }

    pub fn deserialize(raw: &str) -> Result<Self, String> {
        let mut enable = None;
        let mut captured_at_ms = 0i64;
        for line in raw.lines() {
            if let Some(v) = line.strip_prefix("enable_clipboard_history=") {
                enable = if v == "ABSENT" {
                    None
                } else {
                    Some(v.parse::<u32>().map_err(|e| format!("bad value: {e}"))?)
                };
            } else if let Some(t) = line.strip_prefix("captured_at_ms=") {
                captured_at_ms = t.parse::<i64>().map_err(|e| format!("bad timestamp: {e}"))?;
            }
        }
        Ok(Self {
            enable_clipboard_history: enable,
            captured_at_ms,
        })
    }

    pub fn write_journal(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, self.serialize())?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn read_journal(path: &Path) -> Result<Self, String> {
        let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
        Self::deserialize(&raw)
    }
}
