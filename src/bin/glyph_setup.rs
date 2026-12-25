#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::HSTRING;
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO,
};

const EMBEDDED_GLYPH_EXE: &[u8] = include_bytes!("../../target/release/glyph.exe");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\GLYPH";
const CLIPBOARD_KEY: &str = r"HKCU\Software\Microsoft\Clipboard";

fn msg_box(title: &str, text: &str, flags: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE) -> i32 {
    let t = HSTRING::from(title);
    let m = HSTRING::from(text);
    unsafe { MessageBoxW(None, &m, &t, flags).0 }
}

fn run_hidden(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn install_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("Programs").join("GLYPH")
}

fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("glyph-clipboard")
}

fn shortcut_path() -> PathBuf {
    let appdata = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    appdata
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("GLYPH.lnk")
}

fn stop_running_glyph() {
    let _ = run_hidden("taskkill.exe", &["/F", "/IM", "glyph.exe"]);
    std::thread::sleep(std::time::Duration::from_millis(350));
}

fn create_shortcut(target_exe: &Path, link_path: &Path) {
    let ps = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $s = $ws.CreateShortcut('{}'); \
         $s.TargetPath = '{}'; \
         $s.WorkingDirectory = '{}'; \
         $s.IconLocation = '{},0'; \
         $s.Description = 'GLYPH — Native Windows Clipboard Manager'; \
         $s.Save()",
        link_path.to_string_lossy().replace('\'', "''"),
        target_exe.to_string_lossy().replace('\'', "''"),
        target_exe.parent().unwrap_or(Path::new(".")).to_string_lossy().replace('\'', "''"),
        target_exe.to_string_lossy().replace('\'', "''"),
    );
    let _ = run_hidden("powershell.exe", &["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps]);
}

fn do_install(silent: bool) -> Result<(), String> {
    let dir = install_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot create install folder: {e}"))?;
    let ddir = data_dir();
    fs::create_dir_all(&ddir).map_err(|e| format!("Cannot create data folder: {e}"))?;

    stop_running_glyph();

    let exe_path = dir.join("glyph.exe");
    fs::write(&exe_path, EMBEDDED_GLYPH_EXE)
        .map_err(|e| format!("Cannot write glyph.exe: {e}"))?;

    let uninst_path = dir.join("glyph-setup.exe");
    if let Ok(self_exe) = std::env::current_exe() {
        if self_exe != uninst_path {
            let _ = fs::copy(&self_exe, &uninst_path);
        }
    }

    // Start Menu shortcut
    create_shortcut(&exe_path, &shortcut_path());

    // Start with Windows (silent background tray launch)
    let run_cmd = format!("\"{}\" --background", exe_path.display());
    run_hidden(
        "reg.exe",
        &["add", RUN_KEY, "/v", "GLYPH", "/t", "REG_SZ", "/d", &run_cmd, "/f"],
    );

    // Disable Windows native Win+V Clipboard History (Win+; Emoji Picker stays enabled!)
    let backup_path = ddir.join("clipboard_takeover_backup.txt");
    if !backup_path.exists() {
        let out = Command::new("reg.exe")
            .args(["query", CLIPBOARD_KEY, "/v", "EnableClipboardHistory"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        let prev = out
            .ok()
            .filter(|o| o.status.success())
            .map(|o| {
                let s = String::from_utf8_lossy(&o.stdout);
                if s.contains("0x0") { "0" } else { "1" }
            })
            .unwrap_or("ABSENT");
        let _ = fs::write(&backup_path, prev);
    }
    run_hidden(
        "reg.exe",
        &[
            "add",
            CLIPBOARD_KEY,
            "/v",
            "EnableClipboardHistory",
            "/t",
            "REG_DWORD",
            "/d",
            "0",
            "/f",
        ],
    );

    // Register in Windows Settings -> Installed Apps for clean uninstall
    let uninst_cmd = format!("\"{}\" --uninstall", uninst_path.display());
    let icon_loc = format!("{},0", exe_path.display());
    let install_loc = dir.to_string_lossy().into_owned();
    let _ = run_hidden("reg.exe", &["add", UNINSTALL_KEY, "/v", "DisplayName", "/t", "REG_SZ", "/d", "GLYPH", "/f"]);
    let _ = run_hidden("reg.exe", &["add", UNINSTALL_KEY, "/v", "DisplayVersion", "/t", "REG_SZ", "/d", env!("CARGO_PKG_VERSION"), "/f"]);
    let _ = run_hidden("reg.exe", &["add", UNINSTALL_KEY, "/v", "Publisher", "/t", "REG_SZ", "/d", "KanzuXHorizon", "/f"]);
    let _ = run_hidden("reg.exe", &["add", UNINSTALL_KEY, "/v", "DisplayIcon", "/t", "REG_SZ", "/d", &icon_loc, "/f"]);
    let _ = run_hidden("reg.exe", &["add", UNINSTALL_KEY, "/v", "InstallLocation", "/t", "REG_SZ", "/d", &install_loc, "/f"]);
    let _ = run_hidden("reg.exe", &["add", UNINSTALL_KEY, "/v", "UninstallString", "/t", "REG_SZ", "/d", &uninst_cmd, "/f"]);
    let _ = run_hidden("reg.exe", &["add", UNINSTALL_KEY, "/v", "NoModify", "/t", "REG_DWORD", "/d", "1", "/f"]);
    let _ = run_hidden("reg.exe", &["add", UNINSTALL_KEY, "/v", "NoRepair", "/t", "REG_DWORD", "/d", "1", "/f"]);

    // Launch GLYPH silently in the system tray immediately
    let _ = Command::new(&exe_path)
        .arg("--background")
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();

    if !silent {
        msg_box(
            "GLYPH Installed",
            "GLYPH v0.1.0 is installed and running in your system tray.\n\n\
             • Press Win + V anytime to open GLYPH.\n\
             • Win + ; (Emoji Picker) remains enabled.\n\
             • Start with Windows is enabled.\n\
             • Manage or uninstall anytime via Windows Settings → Installed Apps.",
            MB_OK | MB_ICONINFORMATION,
        );
    }
    Ok(())
}

fn do_uninstall(silent: bool) {
    stop_running_glyph();

    let _ = fs::remove_file(shortcut_path());
    let _ = run_hidden("reg.exe", &["delete", RUN_KEY, "/v", "GLYPH", "/f"]);
    let _ = run_hidden("reg.exe", &["delete", UNINSTALL_KEY, "/f"]);

    // Restore Windows native Win+V Clipboard History setting
    let backup_path = data_dir().join("clipboard_takeover_backup.txt");
    if let Ok(raw) = fs::read_to_string(&backup_path) {
        let prev = raw.trim();
        if prev == "ABSENT" {
            let _ = run_hidden("reg.exe", &["delete", CLIPBOARD_KEY, "/v", "EnableClipboardHistory", "/f"]);
        } else {
            let val = if prev == "0" { "0" } else { "1" };
            let _ = run_hidden(
                "reg.exe",
                &["add", CLIPBOARD_KEY, "/v", "EnableClipboardHistory", "/t", "REG_DWORD", "/d", val, "/f"],
            );
        }
        let _ = fs::remove_file(&backup_path);
    } else {
        let _ = run_hidden(
            "reg.exe",
            &["add", CLIPBOARD_KEY, "/v", "EnableClipboardHistory", "/t", "REG_DWORD", "/d", "1", "/f"],
        );
    }

    let dir = install_dir();
    let _ = fs::remove_file(dir.join("glyph.exe"));

    if !silent {
        msg_box(
            "GLYPH Uninstalled",
            "GLYPH has been removed and Windows native Win + V has been restored.\n\n\
             Your encrypted history database in %LOCALAPPDATA%\\glyph-clipboard was preserved.",
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let silent = args.iter().any(|a| a == "--silent");
    let uninstall = args.iter().any(|a| a == "--uninstall");

    if uninstall {
        if !silent {
            let ans = msg_box(
                "Uninstall GLYPH",
                "Remove GLYPH, disable Start with Windows, and restore native Win + V?",
                MB_YESNO | MB_ICONQUESTION,
            );
            if ans != IDYES.0 {
                return;
            }
        }
        do_uninstall(silent);
        return;
    }

    if !silent {
        let ans = msg_box(
            "Install GLYPH v0.1.0",
            "Install GLYPH to %LOCALAPPDATA%\\Programs\\GLYPH?\n\n\
             • Enables Start with Windows (silent tray launch)\n\
             • Replaces Windows native Win + V (keeps Win + ; Emoji)\n\
             • Adds Start Menu shortcut & Installed Apps uninstaller\n\
             • 100% local & encrypted (DPAPI + AES-256-GCM)",
            MB_YESNO | MB_ICONQUESTION,
        );
        if ans != IDYES.0 {
            return;
        }
    }

    if let Err(e) = do_install(silent) {
        if !silent {
            msg_box("GLYPH Install Error", &e, MB_OK | MB_ICONERROR);
        }
        std::process::exit(1);
    }
}
