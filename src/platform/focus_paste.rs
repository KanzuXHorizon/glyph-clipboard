use crate::core::domain::RetentionClass;
use std::mem::size_of;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel,
    TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, OpenProcessToken,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_CONTROL, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, IsWindow, SetForegroundWindow,
};

/// Immutable snapshot of the destination window identity captured before popup opens.
/// Includes `process_start_filetime` to defend against PID and HWND reuse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetIdentity {
    pub hwnd: isize,
    pub pid: u32,
    pub process_start_filetime: Option<u64>,
    pub integrity_rid: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PopupPasteState {
    Idle,
    PopupOpen { target: TargetIdentity },
    ValidatingPaste { target: TargetIdentity, is_vault: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteSafetyDecision {
    AllowInject,
    /// Target window closed, HWND/PID reused, or foreground changed (e.g. Alt+Tab).
    CancelUncertainTarget,
    /// Target runs at a higher integrity level (UIPI); never auto-elevate GLYPH.
    FallbackManualPaste,
    /// Vault item cannot be silently left on the clipboard without explicit user confirmation.
    RequireExplicitVaultConfirm,
}

impl PopupPasteState {
    pub fn on_hotkey_toggle(self, target: TargetIdentity) -> Self {
        match self {
            PopupPasteState::Idle => PopupPasteState::PopupOpen { target },
            // Suppress duplicate popup if already open.
            PopupPasteState::PopupOpen { .. } => self,
            PopupPasteState::ValidatingPaste { .. } => self,
        }
    }

    pub fn on_cancel_or_session_lock(self) -> Self {
        PopupPasteState::Idle
    }

    pub fn begin_paste(self, retention_class: RetentionClass) -> Self {
        match self {
            PopupPasteState::PopupOpen { target } => PopupPasteState::ValidatingPaste {
                target,
                is_vault: retention_class == RetentionClass::Vault,
            },
            other => other,
        }
    }
}

/// Pure destination safety verifier run immediately before `SendInput`.
/// Any uncertain/changed destination MUST return `CancelUncertainTarget`.
pub fn evaluate_paste_destination(
    expected: &TargetIdentity,
    current_foreground: Option<&TargetIdentity>,
    self_integrity_rid: Option<u32>,
    is_vault: bool,
    explicit_vault_copy_confirmed: bool,
) -> PasteSafetyDecision {
    let Some(cur) = current_foreground else {
        return PasteSafetyDecision::CancelUncertainTarget;
    };

    if cur.hwnd != expected.hwnd || cur.pid != expected.pid {
        return PasteSafetyDecision::CancelUncertainTarget;
    }

    if expected.process_start_filetime.is_some()
        && cur.process_start_filetime != expected.process_start_filetime
    {
        return PasteSafetyDecision::CancelUncertainTarget;
    }

    // UIPI integrity check: higher integrity target blocks SendInput from Medium.
    if let (Some(self_rid), Some(target_rid)) = (self_integrity_rid, cur.integrity_rid) {
        if target_rid > self_rid {
            if is_vault && !explicit_vault_copy_confirmed {
                return PasteSafetyDecision::RequireExplicitVaultConfirm;
            }
            return PasteSafetyDecision::FallbackManualPaste;
        }
    }

    PasteSafetyDecision::AllowInject
}

pub fn capture_foreground_identity() -> Option<TargetIdentity> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return None;
    }
    inspect_hwnd_identity(hwnd)
}

pub fn inspect_hwnd_identity(hwnd: HWND) -> Option<TargetIdentity> {
    if hwnd.0.is_null() || !unsafe { IsWindow(hwnd) }.as_bool() {
        return None;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return None;
    }

    let (process_start_filetime, integrity_rid) = unsafe {
        match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(h) => {
                let start = query_process_start_time(h);
                let rid = query_process_integrity_rid(h);
                let _ = CloseHandle(h);
                (start, rid)
            }
            Err(_) => (None, None),
        }
    };

    Some(TargetIdentity {
        hwnd: hwnd.0 as isize,
        pid,
        process_start_filetime,
        integrity_rid,
    })
}

pub fn current_self_integrity_rid() -> Option<u32> {
    unsafe { query_process_integrity_rid(GetCurrentProcess()) }
}

unsafe fn query_process_start_time(handle: windows::Win32::Foundation::HANDLE) -> Option<u64> {
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).ok()?;
    Some(((creation.dwHighDateTime as u64) << 32) | (creation.dwLowDateTime as u64))
}

unsafe fn query_process_integrity_rid(handle: windows::Win32::Foundation::HANDLE) -> Option<u32> {
    let mut token = windows::Win32::Foundation::HANDLE::default();
    OpenProcessToken(handle, TOKEN_QUERY, &mut token).ok()?;
    let mut needed = 0u32;
    let _ = GetTokenInformation(token, TokenIntegrityLevel, None, 0, &mut needed);
    if needed == 0 {
        let _ = CloseHandle(token);
        return None;
    }
    let mut buf = vec![0u8; needed as usize];
    let ok = GetTokenInformation(
        token,
        TokenIntegrityLevel,
        Some(buf.as_mut_ptr() as *mut _),
        needed,
        &mut needed,
    );
    let _ = CloseHandle(token);
    if ok.is_err() {
        return None;
    }
    let tml = &*(buf.as_ptr() as *const TOKEN_MANDATORY_LABEL);
    let count = *GetSidSubAuthorityCount(tml.Label.Sid);
    Some(*GetSidSubAuthority(tml.Label.Sid, (count - 1) as u32))
}

/// Result of attempting focus restore + Ctrl+V injection.
/// Distinguishes `EventsInjected` from verified application receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteOutcome {
    EventsInjected,
    DecisionBlocked(PasteSafetyDecision),
    InputRejected,
}

/// Restores focus cleanly to `expected` without injecting any keystrokes.
/// Used when closing Win+V popup via Esc / toggle-off so typing focus returns immediately.
pub fn restore_focus_to_target(expected: &TargetIdentity) {
    let hwnd = HWND(expected.hwnd as *mut _);
    if !unsafe { IsWindow(hwnd) }.as_bool() {
        return;
    }
    let _ = unsafe { SetForegroundWindow(hwnd) };
}

/// Restores focus to `expected`, waits briefly for Windows to finish the asynchronous
/// foreground switch, revalidates destination identity immediately before `SendInput`,
/// and injects Ctrl+V only when safe.
pub fn safe_paste_to_target(
    expected: &TargetIdentity,
    is_vault: bool,
    explicit_vault_copy_confirmed: bool,
) -> PasteOutcome {
    let hwnd = HWND(expected.hwnd as *mut _);
    if !unsafe { IsWindow(hwnd) }.as_bool() {
        return PasteOutcome::DecisionBlocked(PasteSafetyDecision::CancelUncertainTarget);
    }

    // `SetForegroundWindow` is asynchronous on Windows; poll briefly until the target
    // actually becomes foreground instead of failing immediately with CancelUncertainTarget.
    let mut current = capture_foreground_identity();
    if current.as_ref().map(|c| c.hwnd) != Some(expected.hwnd) {
        let _ = unsafe { SetForegroundWindow(hwnd) };
        for _ in 0..14 {
            std::thread::sleep(std::time::Duration::from_millis(15));
            current = capture_foreground_identity();
            if current.as_ref().map(|c| c.hwnd) == Some(expected.hwnd) {
                break;
            }
        }
    }

    let decision = evaluate_paste_destination(
        expected,
        current.as_ref(),
        current_self_integrity_rid(),
        is_vault,
        explicit_vault_copy_confirmed,
    );
    if decision != PasteSafetyDecision::AllowInject {
        return PasteOutcome::DecisionBlocked(decision);
    }

    // Small settle delay so the destination edit control is ready for Ctrl+V.
    std::thread::sleep(std::time::Duration::from_millis(15));

    let inputs = [
        key_input(VK_CONTROL.0, false),
        key_input(VK_V.0, false),
        key_input(VK_V.0, true),
        key_input(VK_CONTROL.0, true),
    ];
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    if sent == inputs.len() as u32 {
        PasteOutcome::EventsInjected
    } else {
        PasteOutcome::InputRejected
    }
}

fn key_input(vk: u16, key_up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(vk),
                wScan: 0,
                dwFlags: if key_up { KEYEVENTF_KEYUP } else { Default::default() },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}
