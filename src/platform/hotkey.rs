use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::SyncSender;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RMENU,
    VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WM_KEYDOWN,
    WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

/// Configurable hotkey chord (defaults to Win+V with optional fallback e.g. Ctrl+Shift+V).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeyChord {
    pub vk_code: u32,
    pub require_win: bool,
    pub require_ctrl: bool,
    pub require_shift: bool,
    pub require_alt: bool,
}

impl Default for HotkeyChord {
    fn default() -> Self {
        Self {
            vk_code: VK_V.0 as u32,
            require_win: true,
            require_ctrl: false,
            require_shift: false,
            require_alt: false,
        }
    }
}

impl HotkeyChord {
    pub fn fallback_ctrl_shift_v() -> Self {
        Self {
            vk_code: VK_V.0 as u32,
            require_win: false,
            require_ctrl: true,
            require_shift: true,
            require_alt: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ModifierState {
    pub win: bool,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub trigger_held: bool,
}

impl ModifierState {
    /// Pure, allocation-free hotkey matcher with key-repeat suppression.
    /// Returns `true` only on the initial key-down transition matching `chord`.
    pub fn process_key_event(
        &mut self,
        vk_code: u32,
        is_down: bool,
        flags: u32,
        chord: &HotkeyChord,
    ) -> bool {
        // Ignore software-injected key events to avoid self-trigger loops.
        if (flags & LLKHF_INJECTED.0) != 0 {
            return false;
        }

        let is_win = vk_code == VK_LWIN.0 as u32 || vk_code == VK_RWIN.0 as u32;
        let is_ctrl = vk_code == VK_LCONTROL.0 as u32
            || vk_code == VK_RCONTROL.0 as u32
            || vk_code == VK_CONTROL.0 as u32;
        let is_shift = vk_code == VK_LSHIFT.0 as u32
            || vk_code == VK_RSHIFT.0 as u32
            || vk_code == VK_SHIFT.0 as u32;
        let is_alt = vk_code == VK_LMENU.0 as u32
            || vk_code == VK_RMENU.0 as u32
            || vk_code == VK_MENU.0 as u32;

        if is_win {
            self.win = is_down;
            return false;
        }
        if is_ctrl {
            self.ctrl = is_down;
            return false;
        }
        if is_shift {
            self.shift = is_down;
            return false;
        }
        if is_alt {
            self.alt = is_down;
            return false;
        }

        if vk_code == chord.vk_code {
            if !is_down {
                self.trigger_held = false;
                return false;
            }
            if self.trigger_held {
                // Suppress OS auto-repeat while Win+V is held down.
                return false;
            }
            let match_mods = self.win == chord.require_win
                && self.ctrl == chord.require_ctrl
                && self.shift == chord.require_shift
                && self.alt == chord.require_alt;
            if match_mods {
                self.trigger_held = true;
                return true;
            }
        }
        false
    }
}

static mut HOOK_TX: Option<SyncSender<HotkeyEvent>> = None;
static mut HOOK_CHORD: HotkeyChord = HotkeyChord {
    vk_code: 0x56,
    require_win: true,
    require_ctrl: false,
    require_shift: false,
    require_alt: false,
};
static mut MOD_STATE: ModifierState = ModifierState {
    win: false,
    ctrl: false,
    shift: false,
    alt: false,
    trigger_held: false,
};
static HOTKEY_PAUSED: AtomicBool = AtomicBool::new(false);
static CONSUMING_TRIGGER: AtomicBool = AtomicBool::new(false);
static LAST_HOOK_VK: AtomicU32 = AtomicU32::new(0);

/// Sends a harmless unassigned virtual key (`0xE8`) so Windows Explorer sees a
/// completed Win-chord and suppresses both the Start Menu and native Win+V popup.
unsafe fn mask_win_chord() {
    use std::mem::size_of;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
    };
    const VK_DUMMY_MASK: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_DUMMY_MASK,
                    wScan: 0,
                    dwFlags: Default::default(),
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_DUMMY_MASK,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
    ];
    let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
}

#[derive(Debug, Clone, Copy)]
pub enum HotkeyEvent {
    TogglePopup,
}

pub fn set_hotkey_paused(paused: bool) {
    HOTKEY_PAUSED.store(paused, Ordering::Relaxed);
}

/// Syncs cached modifier flags with the real physical keyboard state so a lock screen,
/// sleep/resume, or Alt+Tab can never leave `win`/`ctrl`/`shift`/`alt` stuck.
#[inline]
unsafe fn sync_physical_modifiers(state: &mut ModifierState) {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    let down = |vk: i32| (GetAsyncKeyState(vk) as u16 & 0x8000) != 0;
    state.win = down(VK_LWIN.0 as i32) || down(VK_RWIN.0 as i32);
    state.ctrl = down(VK_CONTROL.0 as i32)
        || down(VK_LCONTROL.0 as i32)
        || down(VK_RCONTROL.0 as i32);
    state.shift = down(VK_SHIFT.0 as i32)
        || down(VK_LSHIFT.0 as i32)
        || down(VK_RSHIFT.0 as i32);
    state.alt = down(VK_MENU.0 as i32)
        || down(VK_LMENU.0 as i32)
        || down(VK_RMENU.0 as i32);
}

unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && !HOTKEY_PAUSED.load(Ordering::Relaxed) {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let msg = wparam.0 as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        if is_down || is_up {
            LAST_HOOK_VK.store(kb.vkCode, Ordering::Relaxed);
            let chord = *std::ptr::addr_of!(HOOK_CHORD);
            let state = &mut *std::ptr::addr_of_mut!(MOD_STATE);
            if CONSUMING_TRIGGER.load(Ordering::Relaxed)
                && kb.vkCode == chord.vk_code
                && (kb.flags.0 & LLKHF_INJECTED.0) == 0
            {
                if is_up {
                    state.trigger_held = false;
                    CONSUMING_TRIGGER.store(false, Ordering::Relaxed);
                }
                return LRESULT(1);
            }
            // Re-sync modifiers right before matching a non-modifier trigger key down.
            if is_down && kb.vkCode == chord.vk_code && (kb.flags.0 & LLKHF_INJECTED.0) == 0 {
                sync_physical_modifiers(state);
            }
            if state.process_key_event(kb.vkCode, is_down, kb.flags.0, &chord) {
                CONSUMING_TRIGGER.store(true, Ordering::Relaxed);
                if chord.require_win {
                    mask_win_chord();
                }
                if let Some(ref tx) = *std::ptr::addr_of!(HOOK_TX) {
                    let _ = tx.try_send(HotkeyEvent::TogglePopup);
                }
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

/// Runs the minimal, non-blocking `WH_KEYBOARD_LL` message loop on a dedicated thread.
pub fn run_hotkey_loop(chord: HotkeyChord, tx: SyncSender<HotkeyEvent>) -> Result<(), String> {
    unsafe {
        HOOK_CHORD = chord;
        HOOK_TX = Some(tx);
        MOD_STATE = ModifierState::default();
    }
    let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), None, 0) }
        .map_err(|e| format!("SetWindowsHookExW failed: {e}"))?;

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = UnhookWindowsHookEx(hook);
        HOOK_TX = None;
    }
    Ok(())
}
