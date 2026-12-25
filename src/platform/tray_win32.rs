use crate::platform::tray::{taskbar_created_message_id, TrayCommand};
use std::sync::mpsc::SyncSender;
use windows::core::w;
use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, LoadIconW, LoadImageW, PostQuitMessage,
    RegisterClassW, SetForegroundWindow, TrackPopupMenu, TranslateMessage, HICON, HWND_MESSAGE,
    IDI_APPLICATION, IMAGE_ICON, MF_SEPARATOR, MF_STRING, MSG, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP,
    WM_RBUTTONUP, WM_USER, WNDCLASSW,
};

const WM_TRAY_CALLBACK: u32 = WM_USER + 42;
const CMD_OPEN: usize = 1001;
const CMD_PAUSE_15: usize = 1002;
const CMD_RESUME: usize = 1003;
const CMD_LOCK_VAULT: usize = 1004;
const CMD_SETTINGS: usize = 1005;
const CMD_EXIT: usize = 1006;

static mut TRAY_TX: Option<SyncSender<TrayCommand>> = None;
static mut TASKBAR_CREATED_MSG: u32 = 0;

fn fill_tip(buf: &mut [u16; 128], text: &str) {
    let encoded: Vec<u16> = text.encode_utf16().collect();
    let n = encoded.len().min(buf.len() - 1);
    buf[..n].copy_from_slice(&encoded[..n]);
    buf[n] = 0;
}

unsafe fn load_glyph_tray_icon() -> HICON {
    // Primary: load embedded PE resource icon directly from glyph.exe (single-executable).
    if let Ok(hmodule) = GetModuleHandleW(None) {
        if let Ok(h) = LoadImageW(
            hmodule,
            windows::core::PCWSTR(32512usize as *const u16), // IDI_APPLICATION / winres default ID 1
            IMAGE_ICON,
            16,
            16,
            Default::default(),
        ) {
            return HICON(h.0);
        }
        if let Ok(h) = LoadImageW(
            hmodule,
            windows::core::PCWSTR(1usize as *const u16),
            IMAGE_ICON,
            16,
            16,
            Default::default(),
        ) {
            return HICON(h.0);
        }
    }
    LoadIconW(None, IDI_APPLICATION).unwrap_or_default()
}

unsafe fn add_tray_icon(hwnd: HWND) -> bool {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY_CALLBACK,
        hIcon: load_glyph_tray_icon(),
        ..Default::default()
    };
    fill_tip(&mut nid.szTip, "GLYPH — Clipboard Manager (Local only)");
    Shell_NotifyIconW(NIM_ADD, &nid).as_bool()
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    };
    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
}

unsafe fn show_context_menu(hwnd: HWND) -> Option<TrayCommand> {
    let menu = CreatePopupMenu().ok()?;
    let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN, w!("Open clipboard (Win+V)"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
    let _ = AppendMenuW(menu, MF_STRING, CMD_PAUSE_15, w!("Pause monitoring (15 min)"));
    let _ = AppendMenuW(menu, MF_STRING, CMD_RESUME, w!("Resume monitoring"));
    let _ = AppendMenuW(menu, MF_STRING, CMD_LOCK_VAULT, w!("Lock Vault"));
    let _ = AppendMenuW(menu, MF_STRING, CMD_SETTINGS, w!("Settings"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
    let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, w!("Exit GLYPH"));

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_NONOTIFY | TPM_LEFTALIGN | TPM_BOTTOMALIGN,
        pt.x,
        pt.y,
        0,
        hwnd,
        None,
    );
    let _ = DestroyMenu(menu);

    match cmd.0 as usize {
        CMD_OPEN => Some(TrayCommand::OpenClipboard),
        CMD_PAUSE_15 => Some(TrayCommand::PauseMinutes(15)),
        CMD_RESUME => Some(TrayCommand::ResumeMonitoring),
        CMD_LOCK_VAULT => Some(TrayCommand::LockVault),
        CMD_SETTINGS => Some(TrayCommand::OpenSettings),
        CMD_EXIT => Some(TrayCommand::Exit),
        _ => None,
    }
}

unsafe extern "system" fn tray_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == TASKBAR_CREATED_MSG && TASKBAR_CREATED_MSG != 0 {
        let _ = add_tray_icon(hwnd);
        return LRESULT(0);
    }
    if msg == WM_TRAY_CALLBACK {
        let ev = lparam.0 as u32;
        if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
            if let Some(ref tx) = *std::ptr::addr_of!(TRAY_TX) {
                let _ = tx.try_send(TrayCommand::OpenClipboard);
            }
            return LRESULT(0);
        }
        if ev == WM_RBUTTONUP {
            if let Some(cmd) = show_context_menu(hwnd) {
                if let Some(ref tx) = *std::ptr::addr_of!(TRAY_TX) {
                    let _ = tx.try_send(cmd);
                }
                if cmd == TrayCommand::Exit {
                    PostQuitMessage(0);
                }
            }
            return LRESULT(0);
        }
    }
    if msg == WM_DESTROY {
        remove_tray_icon(hwnd);
        PostQuitMessage(0);
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Runs the native `Shell_NotifyIconW` tray message loop with `TaskbarCreated` recovery.
pub fn run_tray_loop(tx: SyncSender<TrayCommand>) -> Result<(), String> {
    let class_name = w!("GLYPH_TRAY_WINDOW");
    let hinstance: HMODULE = unsafe { GetModuleHandleW(None) }.map_err(|e| e.to_string())?;
    let wc = WNDCLASSW {
        lpfnWndProc: Some(tray_wndproc),
        hInstance: hinstance.into(),
        lpszClassName: class_name,
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassW(&wc);
        TASKBAR_CREATED_MSG = taskbar_created_message_id();
        TRAY_TX = Some(tx);
    }

    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            class_name,
            w!("GLYPH Tray"),
            Default::default(),
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            None,
            hinstance,
            None,
        )
    }
    .map_err(|e| format!("tray window failed: {e}"))?;

    unsafe {
        let _ = add_tray_icon(hwnd);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        remove_tray_icon(hwnd);
        let _ = DestroyWindow(hwnd);
        TRAY_TX = None;
    }
    Ok(())
}
