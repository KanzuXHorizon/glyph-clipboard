use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

/// Opt-in Windows Run registry entry configuration.
/// Default is disabled. Tests and default startup MUST NOT modify the registry.
pub const RUN_KEY_PATH: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_VALUE_NAME: &str = "GLYPH";
pub const CLIPBOARD_KEY_PATH: &str = r"HKCU\Software\Microsoft\Clipboard";
pub const CLIPBOARD_HISTORY_VALUE: &str = "EnableClipboardHistory";
pub const EXPLORER_ADVANCED_KEY_PATH: &str =
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
pub const DISABLED_HOTKEYS_VALUE: &str = "DisabledHotkeys";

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

/// Pure helper: adds `ch` (uppercased) to a `DisabledHotkeys` string without duplicates
/// and preserving all other user-configured letters.
pub fn merge_disabled_hotkey(existing: &str, ch: char) -> String {
    let target = ch.to_ascii_uppercase();
    let mut out = String::with_capacity(existing.len() + 1);
    let mut found = false;
    for c in existing.chars() {
        let up = c.to_ascii_uppercase();
        if !up.is_ascii_alphanumeric() {
            continue;
        }
        if up == target {
            found = true;
        }
        if !out.contains(up) {
            out.push(up);
        }
    }
    if !found {
        out.push(target);
    }
    out
}

/// Pure helper: removes `ch` (case-insensitive) from a `DisabledHotkeys` string while
/// preserving all other user-configured letters.
pub fn remove_disabled_hotkey(existing: &str, ch: char) -> String {
    let target = ch.to_ascii_uppercase();
    existing
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() && c.to_ascii_uppercase() != target)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn read_disabled_hotkeys_raw() -> String {
    let Ok(out) = run_reg(&[
        "query",
        EXPLORER_ADVANCED_KEY_PATH,
        "/v",
        DISABLED_HOTKEYS_VALUE,
    ]) else {
        return String::new();
    };
    for line in out.lines() {
        if line.contains(DISABLED_HOTKEYS_VALUE) && line.contains("REG_SZ") {
            if let Some(idx) = line.find("REG_SZ") {
                return line[idx + "REG_SZ".len()..].trim().to_string();
            }
        }
    }
    String::new()
}

/// Returns `true` when `Explorer\Advanced\DisabledHotkeys` includes `'V'`.
/// Note: only unregisters `Win + V` in `explorer.exe`; `Win + ;` Emoji Picker is unaffected.
pub fn is_win_v_hotkey_disabled() -> bool {
    read_disabled_hotkeys_raw()
        .chars()
        .any(|c| c.to_ascii_uppercase() == 'V')
}

/// Returns `true` when Windows native `Win+V` Clipboard History is disabled (`EnableClipboardHistory == 0`).
/// Note: `Win + ;` Emoji Picker is a separate Windows feature and remains enabled.
pub fn is_windows_win_v_disabled() -> bool {
    match run_reg(&["query", CLIPBOARD_KEY_PATH, "/v", CLIPBOARD_HISTORY_VALUE]) {
        Ok(s) => s.contains("0x0"),
        Err(_) => false,
    }
}

/// Toggles Windows native `Win+V` replacement cleanly:
/// - `EnableClipboardHistory = 0` (stops native clipboard history service)
/// - `Explorer\Advanced\DisabledHotkeys` += `'V'` (prevents the "Let's get started" Win+V UI)
/// Leaves `Win + ;` Emoji Picker and all other Windows shortcuts completely untouched.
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

    let current = read_disabled_hotkeys_raw();
    let updated = if replace {
        merge_disabled_hotkey(&current, 'V')
    } else {
        remove_disabled_hotkey(&current, 'V')
    };
    if updated.is_empty() {
        let _ = run_reg(&[
            "delete",
            EXPLORER_ADVANCED_KEY_PATH,
            "/v",
            DISABLED_HOTKEYS_VALUE,
            "/f",
        ]);
    } else {
        run_reg(&[
            "add",
            EXPLORER_ADVANCED_KEY_PATH,
            "/v",
            DISABLED_HOTKEYS_VALUE,
            "/t",
            "REG_SZ",
            "/d",
            &updated,
            "/f",
        ])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_hotkeys_merge_and_remove_preserves_other_keys() {
        assert_eq!(merge_disabled_hotkey("", 'v'), "V");
        assert_eq!(merge_disabled_hotkey("S", 'V'), "SV");
        assert_eq!(merge_disabled_hotkey("SV", 'v'), "SV");
        assert_eq!(merge_disabled_hotkey("vs", 'V'), "VS");

        assert_eq!(remove_disabled_hotkey("V", 'V'), "");
        assert_eq!(remove_disabled_hotkey("SV", 'v'), "S");
        assert_eq!(remove_disabled_hotkey("SVX", 'V'), "SX");
        assert_eq!(remove_disabled_hotkey("", 'V'), "");
    }
}
