use glyph::core::domain::{ClipId, FormatKind, FormatVariantInput, SemanticKind, SourceApp};
use glyph::core::privacy::{evaluate_text_sensitivity, is_app_denied, SecretRule};
use glyph::core::retention::RetentionPolicy;
use glyph::core::search::{
    BoundedSearchIndex, DeepSearchProvider, SearchHit, SearchQuery, SearchTier,
    truncate_utf8_bytes,
};
use glyph::storage::crypto::KeyRing;
use glyph::storage::{GlyphStore, StorageError};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glyph-test-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    dir
}

#[test]
fn dpapi_persistence_and_multi_format_dedup() {
    let dir = temp_dir("persist");
    let src = SourceApp {
        exe_name: "code.exe".into(),
        display_name: "VS Code".into(),
        window_title: Some("secret_title.rs".into()),
    };

    let clip_id = {
        let mut store = GlyphStore::open(&dir).expect("open store");
        let r1 = store
            .save_clip(
                SemanticKind::Code,
                Some(&src),
                &[FormatVariantInput {
                    kind: FormatKind::UnicodeText,
                    bytes: b"fn hello() {}".to_vec(),
                    mime: Some("text/plain".into()),
                }],
                1_000,
            )
            .expect("save 1");
        assert!(!r1.was_duplicate);
        assert_eq!(r1.added_formats, 1);

        // Re-copy same Unicode WITH richer HTML format -> must stack & attach HTML!
        let r2 = store
            .save_clip(
                SemanticKind::Code,
                Some(&src),
                &[
                    FormatVariantInput {
                        kind: FormatKind::UnicodeText,
                        bytes: b"fn hello() {}".to_vec(),
                        mime: Some("text/plain".into()),
                    },
                    FormatVariantInput {
                        kind: FormatKind::Html,
                        bytes: b"<b>fn hello() {}</b>".to_vec(),
                        mime: Some("text/html".into()),
                    },
                ],
                2_000,
            )
            .expect("save 2");
        assert!(r2.was_duplicate);
        assert_eq!(r2.id, r1.id);
        assert_eq!(r2.added_formats, 1);

        store.mark_used(r1.id, 3_000).expect("mark used");
        r1.id
    };

    // Reopen across simulated restart using DPAPI-protected master key.
    let store = GlyphStore::open(&dir).expect("reopen store");
    let meta = store.get_item_meta(clip_id).expect("meta").expect("exists");
    assert_eq!(meta.copy_count, 2);
    assert_eq!(meta.created_at, 1_000); // immutable
    assert_eq!(meta.last_copied_at, 2_000);
    assert_eq!(meta.last_used_at, Some(3_000));
    assert_eq!(meta.formats.len(), 2);

    let html_var = meta
        .formats
        .iter()
        .find(|f| f.kind == FormatKind::Html)
        .expect("html preserved");
    let html_pt = store
        .read_variant_plaintext(clip_id, html_var)
        .expect("decrypt html");
    assert_eq!(html_pt, b"<b>fn hello() {}</b>");

    drop(store);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn privacy_canary_zero_plaintext_on_disk() {
    let dir = temp_dir("canary");
    let canary_body = "GLYPH_CANARY_BODY_9918273645_TIENG_VIET";
    let canary_exe = "GLYPH_CANARY_EXE_app.exe";
    let canary_title = "GLYPH_CANARY_TITLE_bank_statement";
    let canary_mime = "application/x-glyph-canary-mime";

    let mut store = GlyphStore::open(&dir).expect("open");
    let src = SourceApp {
        exe_name: canary_exe.into(),
        display_name: "Canary".into(),
        window_title: Some(canary_title.into()),
    };
    store
        .save_clip(
            SemanticKind::PlainText,
            Some(&src),
            &[FormatVariantInput {
                kind: FormatKind::UnicodeText,
                bytes: canary_body.as_bytes().to_vec(),
                mime: Some(canary_mime.into()),
            }],
            10_000,
        )
        .expect("save canary");
    drop(store);

    let canaries = [canary_body, canary_exe, canary_title, canary_mime];
    scan_dir_for_plaintext(&dir, &canaries);

    let _ = fs::remove_dir_all(&dir);
}

fn scan_dir_for_plaintext(dir: &PathBuf, canaries: &[&str]) {
    for entry in fs::read_dir(dir).expect("read_dir") {
        let entry = entry.expect("entry");
        let path = entry.path();
        if path.is_dir() {
            scan_dir_for_plaintext(&path, canaries);
            continue;
        }
        let bytes = fs::read(&path).expect("read file");
        for c in canaries {
            let needle = c.as_bytes();
            let found = bytes.windows(needle.len()).any(|w| w == needle);
            assert!(!found, "Plaintext canary leaked in {:?}", path);
        }
    }
}

#[test]
fn tamper_and_wrong_key_rejected_without_reset() {
    let dir = temp_dir("tamper");
    let (ring, _) = KeyRing::generate_new().expect("k1");
    let mut store = GlyphStore::open_with_keyring(&dir, ring).expect("open");
    let res = store
        .save_clip(
            SemanticKind::PlainText,
            None,
            &[FormatVariantInput {
                kind: FormatKind::UnicodeText,
                bytes: b"sensitive record".to_vec(),
                mime: None,
            }],
            100,
        )
        .expect("save");
    let meta = store.get_item_meta(res.id).expect("meta").expect("exists");
    let var = &meta.formats[0];

    // Force external blob check by testing a large payload above inline threshold.
    let big_bytes = vec![b'x'; 20 * 1024];
    let big_res = store
        .save_clip(
            SemanticKind::PlainText,
            None,
            &[FormatVariantInput {
                kind: FormatKind::UnicodeText,
                bytes: big_bytes,
                mime: None,
            }],
            101,
        )
        .expect("save big");
    let big_meta = store.get_item_meta(big_res.id).expect("bmeta").expect("exists");
    let big_var = &big_meta.formats[0];
    let blob_rel = big_var.blob_rel_path.as_deref().expect("external blob");

    // Flip 1 byte in encrypted blob -> must reject.
    let blob_path = store.blobs_dir().join(blob_rel);
    let mut enc = fs::read(&blob_path).expect("read blob");
    let last = enc.len() - 1;
    enc[last] ^= 0x01;
    fs::write(&blob_path, &enc).expect("write tampered blob");
    assert!(store.read_variant_plaintext(big_res.id, big_var).is_err());

    // Wrong key -> must fail cleanly, DB row still exists.
    drop(store);
    let (wrong_ring, _) = KeyRing::generate_new().expect("k2");
    let store2 = GlyphStore::open_with_keyring(&dir, wrong_ring).expect("open wrong key");
    assert_eq!(store2.count_clips().expect("count"), 2);
    assert!(store2.read_variant_plaintext(res.id, var).is_err());
    assert!(store2.read_variant_plaintext(big_res.id, big_var).is_err());

    drop(store2);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn orphan_cleanup_and_corrupt_db_backup() {
    let dir = temp_dir("recovery");
    let mut store = GlyphStore::open(&dir).expect("open");
    store
        .save_clip(
            SemanticKind::PlainText,
            None,
            &[FormatVariantInput {
                kind: FormatKind::UnicodeText,
                bytes: b"keep me".to_vec(),
                mime: None,
            }],
            100,
        )
        .expect("save");

    // Simulate crash leftovers.
    fs::write(store.blobs_dir().join("orphan.bin"), b"junk").expect("orphan");
    fs::write(store.blobs_dir().join("partial.bin.tmp"), b"tmp").expect("tmp");
    let removed = store.reconcile_orphans().expect("cleanup");
    assert_eq!(removed, 2);
    assert_eq!(store.count_clips().expect("count"), 1);
    drop(store);

    // Simulate corrupt DB file -> must back up and return error, never silently wipe.
    fs::write(dir.join("glyph.db"), b"NOT_A_VALID_SQLITE_HEADER_123456").expect("corrupt");
    match GlyphStore::open(&dir) {
        Err(StorageError::Migration(
            glyph::storage::migrations::MigrationError::CorruptBackedUp { backup_path },
        )) => {
            assert!(backup_path.exists());
        }
        other => panic!("expected CorruptBackedUp, got {:?}", other.map(|_| "ok")),
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pinned_exempt_retention_removes_blobs() {
    let dir = temp_dir("retention");
    let mut store = GlyphStore::open(&dir).expect("open");
    let old = store
        .save_clip(
            SemanticKind::PlainText,
            None,
            &[FormatVariantInput {
                kind: FormatKind::UnicodeText,
                bytes: b"old unpinned".to_vec(),
                mime: None,
            }],
            1_000,
        )
        .expect("old");
    let old_pinned = store
        .save_clip(
            SemanticKind::PlainText,
            None,
            &[FormatVariantInput {
                kind: FormatKind::UnicodeText,
                bytes: b"old pinned".to_vec(),
                mime: None,
            }],
            1_000,
        )
        .expect("old_pinned");
    store.set_pinned(old_pinned.id, true).expect("pin");

    let policy = RetentionPolicy {
        max_age_ms: 5_000,
        ..Default::default()
    };
    let pruned = store.apply_retention(100_000, &policy).expect("prune");
    assert_eq!(pruned, 1);
    assert!(store.get_item_meta(old.id).expect("m").is_none());
    assert!(store.get_item_meta(old_pinned.id).expect("m").is_some());
    assert_eq!(store.reconcile_orphans().expect("orphans"), 0);

    drop(store);
    let _ = fs::remove_dir_all(&dir);
}

struct StubDeepProvider;
impl DeepSearchProvider for StubDeepProvider {
    fn search_deep(
        &self,
        _query: &SearchQuery,
        _already_matched: &[ClipId],
        _cancel: &AtomicBool,
        _limit: usize,
    ) -> Vec<SearchHit> {
        vec![SearchHit {
            id: ClipId(999),
            tier: SearchTier::Tier2DeepDecrypted,
            score: 42,
        }]
    }
}

#[test]
fn utf8_vietnamese_search_and_two_tier_contract() {
    let vn = "Xin chào tiếng Việt đầy đủ dấu ăâêôơưđ";
    let cut = truncate_utf8_bytes(vn, 10);
    assert!(std::str::from_utf8(cut.as_bytes()).is_ok());

    let mut idx = BoundedSearchIndex::new(256, 100);
    idx.upsert(
        ClipId(1),
        vn,
        SemanticKind::PlainText,
        Some("code.exe"),
        true,
        500,
    );
    let q = SearchQuery::parse("tieng viet app:code pinned:true");
    let cancel = AtomicBool::new(false);
    let hits = idx.search_two_tier(&q, 5, Some(&StubDeepProvider), &cancel);
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].id, ClipId(1));
    assert_eq!(hits[0].tier, SearchTier::Tier1BoundedIndex);
    assert_eq!(hits[1].id, ClipId(999));
    assert_eq!(hits[1].tier, SearchTier::Tier2DeepDecrypted);
}

#[test]
fn privacy_secret_filter_and_deny_list() {
    assert!(is_app_denied("KeePassXC.exe", &[]));
    assert!(!is_app_denied("notepad.exe", &[]));

    assert_eq!(
        evaluate_text_sensitivity("123456", false).reason,
        Some(SecretRule::NumericOtp)
    );
    assert_eq!(
        evaluate_text_sensitivity("-----BEGIN RSA PRIVATE KEY-----\nabc", false).reason,
        Some(SecretRule::PrivateKeyPem)
    );
    assert_eq!(
        evaluate_text_sensitivity("ghp_123456789012345678901234567890123456", false).reason,
        Some(SecretRule::GitHubToken)
    );
    assert!(!evaluate_text_sensitivity("normal text", true).allow_persist);
    assert!(evaluate_text_sensitivity("cargo build --release", false).allow_persist);
}
