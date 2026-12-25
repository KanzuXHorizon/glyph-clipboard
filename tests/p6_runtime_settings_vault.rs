use glyph::core::config::GlyphSettings;
use glyph::core::domain::{FormatKind, FormatVariantInput, SourceApp};
use glyph::core::paste_stack::PasteStack;
use glyph::core::search_worker::SearchGeneration;
use glyph::core::transforms::{apply_transform, TransformKind};
use glyph::platform::clipboard::CapturedClipboardEvent;
use glyph::platform::runtime::{process_captured_event, CaptureOutcome};
use glyph::platform::tray::{taskbar_created_message_id, TrayStatus};
use glyph::storage::crypto::VaultKey;
use glyph::storage::GlyphStore;
use std::fs;

#[test]
fn settings_atomic_save_validation_and_corrupt_recovery() {
    let dir = std::env::temp_dir().join(format!("glyph-p6-cfg-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let path = dir.join("settings.conf");

    let mut cfg = GlyphSettings::default();
    cfg.theme_mode = "invalid_theme".into();
    cfg.retention_days = 99_999;
    cfg.excluded_apps = vec!["KeePass.exe".into(), "1Password.exe".into()];
    cfg.save_atomic(&path).expect("save");

    let (loaded, was_corrupt) = GlyphSettings::load_or_default(&path);
    assert!(!was_corrupt);
    assert_eq!(loaded.theme_mode, "system");
    assert_eq!(loaded.retention_days, 3650);
    assert!(!loaded.persistent_takeover_enabled);
    assert_eq!(loaded.excluded_apps.len(), 2);

    fs::write(&path, "CORRUPT_NO_EQUALS").expect("corrupt");
    let (fallback, was_corrupt2) = GlyphSettings::load_or_default(&path);
    assert!(was_corrupt2);
    assert_eq!(fallback, GlyphSettings::default());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn vault_argon2id_wrap_and_wrong_passphrase_non_destructive() {
    let (vk1, wrapped) =
        VaultKey::generate_and_wrap_with_passphrase("correct-vault-pass").expect("wrap");
    let ct = vk1.encrypt(b"private-note", b"vault:1").expect("enc");

    // Wrong passphrase fails cleanly.
    assert!(VaultKey::unwrap_with_passphrase(&wrapped, "wrong-pass").is_err());

    // Correct passphrase unwraps the exact same root key.
    let vk2 = VaultKey::unwrap_with_passphrase(&wrapped, "correct-vault-pass").expect("unwrap");
    let pt = vk2.decrypt(&ct, b"vault:1").expect("dec");
    assert_eq!(pt, b"private-note");
}

#[test]
fn signed_url_is_never_corrupted_by_strip_transform() {
    let signed = "https://bucket.s3.amazonaws.com/f?X-Amz-Signature=abc123&utm_source=mail";
    assert_eq!(apply_transform(TransformKind::StripUrlTracking, signed), signed);

    let token_url = "https://api.example.com/dl?token=secret&fbclid=xyz";
    assert_eq!(
        apply_transform(TransformKind::StripUrlTracking, token_url),
        token_url
    );
}

#[test]
fn paste_stack_confirm_sent_preserves_item_on_failure() {
    let mut stack = PasteStack::new();
    stack.push("field-1");
    stack.push("field-2");
    assert_eq!(stack.confirm_sent(false), None);
    assert_eq!(stack.peek(), Some(&"field-1"));
    assert_eq!(stack.confirm_sent(true), Some("field-1"));
    assert_eq!(stack.peek(), Some(&"field-2"));
}

#[test]
fn search_generation_rejects_stale_workers() {
    let gen = SearchGeneration::new();
    let g1 = gen.begin_next();
    assert!(gen.is_current(g1));
    let g2 = gen.begin_next();
    assert!(!gen.is_current(g1));
    assert!(gen.is_current(g2));
}

#[test]
fn runtime_capture_pipeline_enforces_privacy_and_saves_valid_clips() {
    let dir = std::env::temp_dir().join(format!("glyph-p6-rt-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut store = GlyphStore::open(&dir).expect("open");
    let mut settings = GlyphSettings::default();

    let ev_secret = CapturedClipboardEvent {
        sequence: 1,
        os_excluded: false,
        source: Some(SourceApp {
            exe_name: "notepad.exe".into(),
            display_name: "Notepad".into(),
            window_title: None,
        }),
        variants: vec![FormatVariantInput {
            kind: FormatKind::UnicodeText,
            bytes: b"123456".to_vec(),
            mime: None,
        }],
    };
    assert_eq!(
        process_captured_event(&mut store, &settings, &ev_secret, 100),
        CaptureOutcome::SkippedSecret
    );

    let ev_ok = CapturedClipboardEvent {
        sequence: 2,
        os_excluded: false,
        source: Some(SourceApp {
            exe_name: "code.exe".into(),
            display_name: "VS Code".into(),
            window_title: None,
        }),
        variants: vec![FormatVariantInput {
            kind: FormatKind::UnicodeText,
            bytes: b"cargo test --workspace".to_vec(),
            mime: None,
        }],
    };
    assert_eq!(
        process_captured_event(&mut store, &settings, &ev_ok, 200),
        CaptureOutcome::Saved
    );

    settings.monitoring_enabled = false;
    assert_eq!(
        process_captured_event(&mut store, &settings, &ev_ok, 300),
        CaptureOutcome::SkippedPaused
    );

    assert_eq!(store.count_clips().expect("count"), 1);
    assert!(taskbar_created_message_id() > 0);
    assert!(TrayStatus {
        monitoring_active: true,
        vault_unlocked: false
    }
    .tooltip()
    .contains("Vault locked"));

    drop(store);
    let _ = fs::remove_dir_all(&dir);
}
