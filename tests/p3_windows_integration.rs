use glyph::core::domain::RetentionClass;
use glyph::platform::focus_paste::{
    evaluate_paste_destination, PasteSafetyDecision, PopupPasteState, TargetIdentity,
};
use glyph::platform::hotkey::{HotkeyChord, ModifierState};
use glyph::platform::instance::SingleInstanceGuard;
use glyph::platform::takeover::TakeoverSnapshot;
use std::fs;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LCONTROL, VK_LSHIFT, VK_LWIN, VK_V};
use windows::Win32::UI::WindowsAndMessaging::LLKHF_INJECTED;

#[test]
fn single_instance_guard_enforced() {
    let g1 = SingleInstanceGuard::acquire().expect("g1").expect("primary");
    let g2 = SingleInstanceGuard::acquire().expect("g2");
    assert!(g2.is_none());
    drop(g1);
    let g3 = SingleInstanceGuard::acquire().expect("g3");
    assert!(g3.is_some());
}

#[test]
fn hotkey_repeat_suppression_injected_and_fallback() {
    let win_v = HotkeyChord::default();
    let mut state = ModifierState::default();

    // Win down, V down -> triggers once.
    assert!(!state.process_key_event(VK_LWIN.0 as u32, true, 0, &win_v));
    assert!(state.process_key_event(VK_V.0 as u32, true, 0, &win_v));
    // OS auto-repeat while held -> suppressed.
    assert!(!state.process_key_event(VK_V.0 as u32, true, 0, &win_v));
    // Injected V -> ignored.
    assert!(!state.process_key_event(VK_V.0 as u32, false, LLKHF_INJECTED.0, &win_v));
    // Release V, re-press V -> triggers again.
    assert!(!state.process_key_event(VK_V.0 as u32, false, 0, &win_v));
    assert!(state.process_key_event(VK_V.0 as u32, true, 0, &win_v));

    // Fallback Ctrl+Shift+V chord.
    let fb = HotkeyChord::fallback_ctrl_shift_v();
    let mut s2 = ModifierState::default();
    assert!(!s2.process_key_event(VK_LCONTROL.0 as u32, true, 0, &fb));
    assert!(!s2.process_key_event(VK_LSHIFT.0 as u32, true, 0, &fb));
    assert!(s2.process_key_event(VK_V.0 as u32, true, 0, &fb));
}

#[test]
fn paste_destination_safety_and_vault_uipi() {
    let target = TargetIdentity {
        hwnd: 0x1234,
        pid: 4242,
        process_start_filetime: Some(99_001),
        integrity_rid: Some(0x2000),
    };

    // State machine prevents duplicate popup & cancels on session lock.
    let s1 = PopupPasteState::Idle.on_hotkey_toggle(target.clone());
    assert!(matches!(s1, PopupPasteState::PopupOpen { .. }));
    let s2 = s1.clone().on_hotkey_toggle(target.clone());
    assert_eq!(s1, s2);
    assert_eq!(
        s2.on_cancel_or_session_lock(),
        PopupPasteState::Idle
    );
    assert!(matches!(
        s1.begin_paste(RetentionClass::Vault),
        PopupPasteState::ValidatingPaste { is_vault: true, .. }
    ));

    // Exact match at Medium integrity -> allow inject.
    assert_eq!(
        evaluate_paste_destination(&target, Some(&target), Some(0x2000), false, false),
        PasteSafetyDecision::AllowInject
    );

    // Alt+Tab or target closed -> cancel.
    assert_eq!(
        evaluate_paste_destination(&target, None, Some(0x2000), false, false),
        PasteSafetyDecision::CancelUncertainTarget
    );
    let mut alt_tab = target.clone();
    alt_tab.hwnd = 0x9999;
    assert_eq!(
        evaluate_paste_destination(&target, Some(&alt_tab), Some(0x2000), false, false),
        PasteSafetyDecision::CancelUncertainTarget
    );

    // HWND/PID reused with different process creation timestamp -> cancel.
    let mut reused = target.clone();
    reused.process_start_filetime = Some(99_999);
    assert_eq!(
        evaluate_paste_destination(&target, Some(&reused), Some(0x2000), false, false),
        PasteSafetyDecision::CancelUncertainTarget
    );

    // Elevated target (High integrity 0x3000) -> UIPI fallback; Vault requires explicit confirm!
    let mut elevated = target.clone();
    elevated.integrity_rid = Some(0x3000);
    assert_eq!(
        evaluate_paste_destination(&elevated, Some(&elevated), Some(0x2000), false, false),
        PasteSafetyDecision::FallbackManualPaste
    );
    assert_eq!(
        evaluate_paste_destination(&elevated, Some(&elevated), Some(0x2000), true, false),
        PasteSafetyDecision::RequireExplicitVaultConfirm
    );
    assert_eq!(
        evaluate_paste_destination(&elevated, Some(&elevated), Some(0x2000), true, true),
        PasteSafetyDecision::FallbackManualPaste
    );
}

#[test]
fn takeover_snapshot_journal_preserves_absent_and_values() {
    let dir = std::env::temp_dir().join(format!("glyph-p3-journal-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let path = dir.join("takeover.journal");

    for val in [Some(1), Some(0), None] {
        let snap = TakeoverSnapshot {
            enable_clipboard_history: val,
            captured_at_ms: 1_700_000_000_000,
        };
        snap.write_journal(&path).expect("write");
        let loaded = TakeoverSnapshot::read_journal(&path).expect("read");
        assert_eq!(loaded, snap);
    }

    let _ = fs::remove_dir_all(&dir);
}
