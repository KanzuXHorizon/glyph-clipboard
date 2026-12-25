use windows::core::w;
use windows::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    OpenClipboard,
    PauseMinutes(u32),
    ResumeMonitoring,
    LockVault,
    OpenSettings,
    Exit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrayStatus {
    pub monitoring_active: bool,
    pub vault_unlocked: bool,
}

impl TrayStatus {
    pub fn tooltip(&self) -> &'static str {
        match (self.monitoring_active, self.vault_unlocked) {
            (true, false) => "GLYPH — Monitoring (Vault locked)",
            (true, true) => "GLYPH — Monitoring (Vault unlocked)",
            (false, false) => "GLYPH — Paused (Vault locked)",
            (false, true) => "GLYPH — Paused (Vault unlocked)",
        }
    }
}

/// Registers Windows `TaskbarCreated` message ID so the tray icon can be
/// recreated cleanly after an `explorer.exe` restart.
pub fn taskbar_created_message_id() -> u32 {
    unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }
}
