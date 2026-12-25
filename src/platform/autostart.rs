use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

/// Opt-in Windows Run registry entry configuration.
/// Default is disabled. Tests and default startup MUST NOT modify the registry.
pub const RUN_KEY_PATH: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_VALUE_NAME: &str = "GLYPH";
pub const CLIPBOARD_KEY_PATH: &str = r"HKCU\Software\Microsoft\Clipboard";
pub const CLIPBOARD_HISTORY_VALUE: &str = "EnableClipboardHistory";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutostartSpec {
    pub enabled: bool,
    pub exe_path: String,
}

impl AutostartSpec {
    pub fn command_value(&self) -> String {
        format!("\"{}\" --background", self.exe_path)
    }
}

fn run_reg(args: &[&str]) -> Result<String, String> {
    let out = Command::new("reg.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("reg.exe failed: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    if out.status.success() {
        Ok(stdout)
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if stderr.is_empty() { stdout } else { stderr })
    }
}

/// Checks whether GLYPH is currently registered under `HKCU\...\Run\GLYPH`.
pub fn is_autostart_enabled() -> bool {
    run_reg(&["query", RUN_KEY_PATH, "/v", RUN_VALUE_NAME]).is_ok()
}

/// Enables or disables Start with Windows (`"<exe_path>" --background`).
pub fn set_autostart_enabled(enabled: bool, exe_path: &Path) -> Result<(), String> {
    if enabled {
        let cmd = AutostartSpec {
            enabled: true,
            exe_path: exe_path.to_string_lossy().into_owned(),
        }
        .command_value();
        run_reg(&[
            "add",
            RUN_KEY_PATH,
            "/v",
            RUN_VALUE_NAME,
            "/t",
            "REG_SZ",
            "/d",
            &cmd,
            "/f",
        ])?;
    } else {
        let _ = run_reg(&["delete", RUN_KEY_PATH, "/v", RUN_VALUE_NAME, "/f"]);
    }
    Ok(())
}

/// Returns `true` when Windows native `Win+V` Clipboard History is disabled (`EnableClipboardHistory == 0`).
/// Note: `Win + ;` Emoji Picker is a separate Windows feature and remains enabled.
pub fn is_windows_win_v_disabled() -> bool {
    match run_reg(&["query", CLIPBOARD_KEY_PATH, "/v", CLIPBOARD_HISTORY_VALUE]) {
        Ok(s) => s.contains("0x0"),
        Err(_) => false,
    }
}

/// Toggles Windows native `Win+V` Clipboard History (`0` = replaced by GLYPH, `1` = Windows native).
/// Leaves `Win + ;` Emoji Picker completely untouched.
pub fn set_replace_windows_win_v(replace: bool) -> Result<(), String> {
    let val = if replace { "0" } else { "1" };
    run_reg(&[
        "add",
        CLIPBOARD_KEY_PATH,
        "/v",
        CLIPBOARD_HISTORY_VALUE,
        "/t",
        "REG_DWORD",
        "/d",
        val,
        "/f",
    ])?;
    Ok(())
}
