use glyph::core::domain::{FormatKind, FormatVariantInput, RetentionClass, SemanticKind};
use glyph::core::ephemeral::EphemeralStore;
use glyph::core::privacy::ClipboardAutoClearPlan;
use glyph::core::search::SearchQuery;
use glyph::storage::crypto::{open_portable_backup, seal_portable_backup, KeyRing, VaultKey};
use glyph::storage::{GlyphStore, StorageError};
use rusqlite::Connection;
use std::fs;
use std::path::PathBuf;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glyph-ret-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    dir
}

#[test]
fn ephemeral_is_ram_only_and_expires() {
    let dir = temp_dir("ephemeral");
    let mut store = GlyphStore::open(&dir).expect("open");
    let err = store.save_clip_with_class(
        SemanticKind::PlainText,
        None,
        &[FormatVariantInput {
            kind: FormatKind::UnicodeText,
            bytes: b"one-time secret".to_vec(),
            mime: None,
        }],
        RetentionClass::Ephemeral,
        1_000,
    );
    assert!(matches!(err, Err(StorageError::EphemeralNotPersistable)));
    assert_eq!(store.count_clips().expect("count"), 0);

    let mut ram = EphemeralStore::new(16);
    let id = ram.insert(b"temp-code".to_vec(), None, 1_000, 5_000);
    assert!(ram.get(id, 4_000).is_some());
    assert!(ram.get(id, 6_001).is_none());
    assert!(ram.is_empty());

    drop(store);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn vault_key_separation_auto_lock_and_search_exclusion() {
    let dir = temp_dir("vault");
    let mut store = GlyphStore::open(&dir).expect("open");
    let history_res = store
        .save_clip_with_class(
            SemanticKind::PlainText,
            None,
            &[FormatVariantInput {
                kind: FormatKind::UnicodeText,
                bytes: b"normal searchable history".to_vec(),
                mime: None,
            }],
            RetentionClass::History,
            1_000,
        )
        .expect("history");

    // Vault must fail while locked.
    let locked_err = store.save_clip_with_class(
        SemanticKind::PlainText,
        None,
        &[FormatVariantInput {
            kind: FormatKind::UnicodeText,
            bytes: b"vault secret alpha".to_vec(),
            mime: None,
        }],
        RetentionClass::Vault,
        1_000,
    );
    assert!(matches!(locked_err, Err(StorageError::VaultLocked)));

    // Unlock with independent VaultKey derived from passphrase.
    let salt = [7u8; 16];
    let vk = VaultKey::from_passphrase("correct-horse-battery", &salt).expect("vk");
    store.unlock_vault(vk);
    let vault_res = store
        .save_clip_with_class(
            SemanticKind::PlainText,
            None,
            &[FormatVariantInput {
                kind: FormatKind::UnicodeText,
                bytes: b"vault secret alpha".to_vec(),
                mime: None,
            }],
            RetentionClass::Vault,
            2_000,
        )
        .expect("vault save");

    // Normal search index must NEVER include Vault entries.
    let idx = store.build_bounded_index(100).expect("index");
    let hits = idx.search(&SearchQuery::parse("alpha"), 10);
    assert!(hits.is_empty());
    assert_eq!(idx.len(), 1);
    assert_eq!(idx.search(&SearchQuery::parse("history"), 10)[0].id, history_res.id);

    // Independent key domains: History KeyRing cannot decrypt Vault ciphertext even with same AAD.
    let (h_ring, _) = KeyRing::generate_new().expect("hring");
    let v_key = VaultKey::from_passphrase("correct-horse-battery", &salt).expect("vk2");
    let ct = v_key.encrypt(b"domain-test", b"same-aad").expect("enc");
    assert!(h_ring.decrypt(&ct, b"same-aad").is_err());

    // Locking Vault blocks subsequent reads immediately.
    store.lock_vault();
    assert!(!store.is_vault_unlocked());
    assert!(matches!(
        store.get_item_meta(vault_res.id),
        Err(StorageError::VaultLocked)
    ));

    drop(store);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn portable_backup_roundtrip_and_wrong_passphrase() {
    let payload = b"GLYPH_BACKUP_CANARY_export_payload_tieng_viet";
    let sealed = seal_portable_backup(payload, "my-strong-passphrase").expect("seal");
    assert!(!sealed.windows(payload.len()).any(|w| w == payload));

    let opened = open_portable_backup(&sealed, "my-strong-passphrase").expect("open");
    assert_eq!(opened, payload);

    assert!(open_portable_backup(&sealed, "wrong-passphrase").is_err());
}

#[test]
fn schema_migration_v1_to_v2_preserves_rows() {
    let dir = temp_dir("mig_v2");
    let db_path = dir.join("glyph.db");
    {
        let conn = Connection::open(&db_path).expect("open v1");
        conn.execute_batch(
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO meta VALUES('schema_version', '1');
             CREATE TABLE clips (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 semantic_kind TEXT NOT NULL,
                 dedup_hash BLOB NOT NULL UNIQUE,
                 copy_count INTEGER NOT NULL DEFAULT 1,
                 primary_byte_len INTEGER NOT NULL,
                 source_exe_enc BLOB,
                 source_title_enc BLOB,
                 created_at INTEGER NOT NULL,
                 last_copied_at INTEGER NOT NULL,
                 last_used_at INTEGER,
                 pinned INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE clip_formats (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 clip_id INTEGER NOT NULL REFERENCES clips(id) ON DELETE CASCADE,
                 format_kind TEXT NOT NULL,
                 format_hash BLOB NOT NULL,
                 byte_len INTEGER NOT NULL,
                 blob_rel_path TEXT NOT NULL,
                 mime_enc BLOB,
                 UNIQUE(clip_id, format_kind)
             );
             INSERT INTO clips (semantic_kind, dedup_hash, primary_byte_len, created_at, last_copied_at, pinned)
             VALUES ('text', zeroblob(32), 5, 100, 100, 1);",
        )
        .expect("seed v1");
    }

    let store = GlyphStore::open(&dir).expect("migrate v2");
    assert_eq!(store.count_clips().expect("count"), 1);
    drop(store);

    let conn = Connection::open(&db_path).expect("verify v2");
    let ver: String = conn
        .query_row("SELECT value FROM meta WHERE key='schema_version';", [], |r| r.get(0))
        .expect("ver");
    assert_eq!(ver, "4");
    let rc: String = conn
        .query_row("SELECT retention_class FROM clips LIMIT 1;", [], |r| r.get(0))
        .expect("rc");
    assert_eq!(rc, "pinned");

    drop(conn);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn clipboard_auto_clear_respects_sequence_number() {
    let plan = ClipboardAutoClearPlan {
        recorded_sequence: 42,
        armed_at_ms: 1_000,
        ttl_ms: 30_000,
    };
    assert!(!plan.should_clear(42, 10_000)); // too early
    assert!(!plan.should_clear(43, 40_000)); // user copied something newer
    assert!(plan.should_clear(42, 31_000));  // safe to clear
}
