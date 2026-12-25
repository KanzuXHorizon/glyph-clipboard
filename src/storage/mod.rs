pub mod blobs;
pub mod crypto;
pub mod migrations;
pub mod vault_auth;

use crate::core::domain::{
    ClipId, ClipItemMeta, DedupHash, FormatKind, FormatVariantInput, FormatVariantMeta,
    RetentionClass, SemanticKind, SourceApp,
};
use crate::core::retention::{select_items_to_prune, RetentionCandidate, RetentionPolicy};
use crate::core::search::{
    fold_vietnamese_ascii, truncate_utf8_bytes, BoundedSearchIndex, DEFAULT_INDEX_BYTE_CAP,
};
use crate::storage::blobs::BlobStore;
use crate::storage::crypto::{CryptoError, KeyRing, VaultKey};
use crate::storage::migrations::{apply_migrations, verify_or_backup_corrupt, MigrationError};
use rand::{rngs::OsRng, RngCore};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("crypto error: {0}")]
    Crypto(#[from] CryptoError),
    #[error("migration error: {0}")]
    Migration(#[from] MigrationError),
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("UTF-8 decode error: {0}")]
    Utf8(#[from] std::string::FromUtf8Error),
    #[error("ephemeral items are RAM-only and cannot be persisted")]
    EphemeralNotPersistable,
    #[error("vault is locked")]
    VaultLocked,
}

pub struct SaveResult {
    pub id: ClipId,
    pub was_duplicate: bool,
    pub added_formats: usize,
}

/// Option A storage engine:
/// - Standard SQLite for metadata, keyed dedup hashes, and format references.
/// - Sensitive metadata (source exe, window title, MIME) and ALL format payloads
///   are encrypted with AES-256-GCM under a DPAPI-protected master key.
/// - Vault entries use an independent VaultKey domain and are excluded from
///   normal search indexes, previews, and exports.
/// - No plaintext FTS5 tables exist on disk.
/// Default hybrid inline storage threshold (updated after P2 threshold benchmark).
pub const DEFAULT_INLINE_THRESHOLD_BYTES: usize = 16 * 1024;

pub struct GlyphStore {
    conn: Connection,
    blobs: BlobStore,
    keys: KeyRing,
    vault_key: Option<VaultKey>,
    db_path: PathBuf,
    inline_threshold_bytes: usize,
}

impl GlyphStore {
    pub fn open(dir: &Path) -> Result<Self, StorageError> {
        std::fs::create_dir_all(dir)?;
        let key_path = dir.join("master.key.dpapi");
        let keys = KeyRing::load_or_create_dpapi(&key_path)?;
        Self::open_with_keyring(dir, keys)
    }

    pub fn open_with_keyring(dir: &Path, keys: KeyRing) -> Result<Self, StorageError> {
        std::fs::create_dir_all(dir)?;
        let db_path = dir.join("glyph.db");
        verify_or_backup_corrupt(&db_path)?;

        let mut conn = Connection::open(&db_path)?;
        apply_migrations(&mut conn)?;
        let blobs = BlobStore::new(dir.join("blobs"))?;

        Ok(Self {
            conn,
            blobs,
            keys,
            vault_key: None,
            db_path,
            inline_threshold_bytes: DEFAULT_INLINE_THRESHOLD_BYTES,
        })
    }

    pub fn set_inline_threshold_bytes(&mut self, bytes: usize) {
        self.inline_threshold_bytes = bytes;
    }

    pub fn inline_threshold_bytes(&self) -> usize {
        self.inline_threshold_bytes
    }

    pub fn unlock_vault(&mut self, vault_key: VaultKey) {
        self.vault_key = Some(vault_key);
    }

    /// Drops and zeroizes the in-memory Vault key immediately (inactivity/session lock).
    pub fn lock_vault(&mut self) {
        self.vault_key = None;
    }

    pub fn is_vault_unlocked(&self) -> bool {
        self.vault_key.is_some()
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn blobs_dir(&self) -> &Path {
        self.blobs.root()
    }

    /// Saves a multi-format clip transactionally under `RetentionClass::History`.
    pub fn save_clip(
        &mut self,
        semantic_kind: SemanticKind,
        source: Option<&SourceApp>,
        variants: &[FormatVariantInput],
        now_ms: i64,
    ) -> Result<SaveResult, StorageError> {
        self.save_clip_with_class(
            semantic_kind,
            source,
            variants,
            RetentionClass::History,
            now_ms,
        )
    }

    /// Saves a multi-format clip transactionally under an explicit retention/security class.
    /// Rejects `Ephemeral` (RAM-only) and requires an unlocked `VaultKey` for `Vault`.
    pub fn save_clip_with_class(
        &mut self,
        semantic_kind: SemanticKind,
        source: Option<&SourceApp>,
        variants: &[FormatVariantInput],
        retention_class: RetentionClass,
        now_ms: i64,
    ) -> Result<SaveResult, StorageError> {
        assert!(!variants.is_empty(), "clip must have at least one format variant");
        if retention_class == RetentionClass::Ephemeral {
            return Err(StorageError::EphemeralNotPersistable);
        }
        let use_vault = retention_class == RetentionClass::Vault;
        if use_vault && self.vault_key.is_none() {
            return Err(StorageError::VaultLocked);
        }

        let dedup_hash = if use_vault {
            let vk = self.vault_key.as_ref().expect("checked");
            if let Some(u) = variants.iter().find(|v| v.kind == FormatKind::UnicodeText) {
                vk.dedup_hash(&u.bytes)
            } else {
                let primary = variants
                    .iter()
                    .max_by_key(|v| v.kind.richness_rank())
                    .expect("non-empty");
                vk.dedup_hash(&primary.bytes)
            }
        } else {
            self.compute_clip_dedup_hash(variants)
        };
        let primary_byte_len = variants
            .iter()
            .max_by_key(|v| v.kind.richness_rank())
            .map(|v| v.bytes.len() as u64)
            .unwrap_or(0);
        let pinned_flag = if retention_class == RetentionClass::Pinned { 1 } else { 0 };

        let existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM clips WHERE dedup_hash = ?1 AND retention_class = ?2;",
                params![dedup_hash.as_slice(), retention_class.as_str()],
                |r| r.get(0),
            )
            .optional()?;

        let mut written_blobs: Vec<String> = Vec::new();
        let tx_result: Result<SaveResult, StorageError> = (|| {
            let tx = self.conn.transaction()?;
            let (clip_id, was_duplicate) = if let Some(id) = existing {
                tx.execute(
                    "UPDATE clips SET copy_count = copy_count + 1, last_copied_at = ?1 WHERE id = ?2;",
                    params![now_ms, id],
                )?;
                (id, true)
            } else {
                let exe_enc = match source {
                    Some(s) => Some(if use_vault {
                        self.vault_key
                            .as_ref()
                            .unwrap()
                            .encrypt(s.exe_name.as_bytes(), b"vault_source_exe")?
                    } else {
                        self.keys.encrypt(s.exe_name.as_bytes(), b"source_exe")?
                    }),
                    None => None,
                };
                let title_enc = match source.and_then(|s| s.window_title.as_deref()) {
                    Some(t) => Some(if use_vault {
                        self.vault_key
                            .as_ref()
                            .unwrap()
                            .encrypt(t.as_bytes(), b"vault_source_title")?
                    } else {
                        self.keys.encrypt(t.as_bytes(), b"source_title")?
                    }),
                    None => None,
                };
                let search_proj_enc = if !use_vault {
                    variants
                        .iter()
                        .find(|v| v.kind == FormatKind::UnicodeText)
                        .and_then(|u| std::str::from_utf8(&u.bytes).ok())
                        .map(|text| {
                            let sliced = truncate_utf8_bytes(text, DEFAULT_INDEX_BYTE_CAP);
                            let folded = fold_vietnamese_ascii(sliced);
                            self.keys.encrypt(folded.as_bytes(), b"search_proj_v1")
                        })
                        .transpose()?
                } else {
                    None
                };
                tx.execute(
                    "INSERT INTO clips (
                        semantic_kind, dedup_hash, copy_count, primary_byte_len,
                        source_exe_enc, source_title_enc, created_at, last_copied_at,
                        pinned, retention_class, search_proj_enc
                    ) VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6, ?6, ?7, ?8, ?9);",
                    params![
                        semantic_kind.as_str(),
                        dedup_hash.as_slice(),
                        primary_byte_len as i64,
                        exe_enc,
                        title_enc,
                        now_ms,
                        pinned_flag,
                        retention_class.as_str(),
                        search_proj_enc,
                    ],
                )?;
                (tx.last_insert_rowid(), false)
            };

            let mut added_formats = 0usize;
            for v in variants {
                let fmt_exists: bool = tx
                    .query_row(
                        "SELECT 1 FROM clip_formats WHERE clip_id = ?1 AND format_kind = ?2;",
                        params![clip_id, v.kind.as_str()],
                        |_| Ok(true),
                    )
                    .optional()?
                    .unwrap_or(false);
                if fmt_exists {
                    continue;
                }

                let (fmt_hash, enc_bytes, key_ver) = if use_vault {
                    let vk = self.vault_key.as_ref().unwrap();
                    let aad = format!("vault_blob:{clip_id}:{}", v.kind.as_str());
                    (
                        vk.dedup_hash(&v.bytes),
                        vk.encrypt(&v.bytes, aad.as_bytes())?,
                        vk.key_version() as i64,
                    )
                } else {
                    let aad = format!("blob:{clip_id}:{}", v.kind.as_str());
                    (
                        self.keys.dedup_hash(&v.bytes),
                        self.keys.encrypt(&v.bytes, aad.as_bytes())?,
                        self.keys.key_version() as i64,
                    )
                };

                let store_inline = v.bytes.len() <= self.inline_threshold_bytes
                    && v.kind != FormatKind::ImagePng
                    && v.kind != FormatKind::ImageThumbnailPng;
                let (blob_rel_path, inline_enc) = if store_inline {
                    (String::new(), Some(enc_bytes))
                } else {
                    let rel_name = random_blob_name();
                    self.blobs.write_atomic(&rel_name, &enc_bytes)?;
                    written_blobs.push(rel_name.clone());
                    (rel_name, None)
                };

                let mime_enc = match &v.mime {
                    Some(m) => {
                        let maad = format!("mime:{clip_id}:{}", v.kind.as_str());
                        Some(if use_vault {
                            self.vault_key
                                .as_ref()
                                .unwrap()
                                .encrypt(m.as_bytes(), maad.as_bytes())?
                        } else {
                            self.keys.encrypt(m.as_bytes(), maad.as_bytes())?
                        })
                    }
                    None => None,
                };

                tx.execute(
                    "INSERT INTO clip_formats (
                        clip_id, format_kind, format_hash, byte_len, blob_rel_path, mime_enc, key_version, inline_enc
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8);",
                    params![
                        clip_id,
                        v.kind.as_str(),
                        fmt_hash.as_slice(),
                        v.bytes.len() as i64,
                        blob_rel_path,
                        mime_enc,
                        key_ver,
                        inline_enc,
                    ],
                )?;
                added_formats += 1;
            }

            tx.commit()?;
            Ok(SaveResult {
                id: ClipId(clip_id),
                was_duplicate,
                added_formats,
            })
        })();

        if tx_result.is_err() {
            for rel in written_blobs {
                self.blobs.delete_quiet(&rel);
            }
        }
        tx_result
    }

    pub fn set_pinned(&self, id: ClipId, pinned: bool) -> Result<(), StorageError> {
        let rc = if pinned { "pinned" } else { "history" };
        self.conn.execute(
            "UPDATE clips SET pinned = ?1, retention_class = ?2 WHERE id = ?3 AND retention_class != 'vault';",
            params![if pinned { 1 } else { 0 }, rc, id.0],
        )?;
        Ok(())
    }

    pub fn mark_used(&self, id: ClipId, now_ms: i64) -> Result<(), StorageError> {
        self.conn.execute(
            "UPDATE clips SET last_used_at = ?1 WHERE id = ?2;",
            params![now_ms, id.0],
        )?;
        Ok(())
    }

    /// Reads metadata only (lazy decryption of payload blobs).
    pub fn get_item_meta(&self, id: ClipId) -> Result<Option<ClipItemMeta>, StorageError> {
        let row = self
            .conn
            .query_row(
                "SELECT id, semantic_kind, dedup_hash, copy_count, primary_byte_len,
                        source_exe_enc, source_title_enc, created_at, last_copied_at,
                        last_used_at, pinned, retention_class
                 FROM clips WHERE id = ?1;",
                params![id.0],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Vec<u8>>(2)?,
                        r.get::<_, u32>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, Option<Vec<u8>>>(5)?,
                        r.get::<_, Option<Vec<u8>>>(6)?,
                        r.get::<_, i64>(7)?,
                        r.get::<_, i64>(8)?,
                        r.get::<_, Option<i64>>(9)?,
                        r.get::<_, i64>(10)?,
                        r.get::<_, String>(11)?,
                    ))
                },
            )
            .optional()?;

        let Some((
            cid,
            sem_s,
            hash_v,
            copy_count,
            primary_byte_len,
            exe_enc,
            title_enc,
            created_at,
            last_copied_at,
            last_used_at,
            pinned_i,
            rc_s,
        )) = row
        else {
            return Ok(None);
        };

        let retention_class = RetentionClass::from_str_id(&rc_s);
        let is_vault = retention_class == RetentionClass::Vault;
        if is_vault && self.vault_key.is_none() {
            return Err(StorageError::VaultLocked);
        }

        let source_exe = match exe_enc {
            Some(b) => Some(String::from_utf8(if is_vault {
                self.vault_key
                    .as_ref()
                    .unwrap()
                    .decrypt(&b, b"vault_source_exe")?
            } else {
                self.keys.decrypt(&b, b"source_exe")?
            })?),
            None => None,
        };
        let source_title = match title_enc {
            Some(b) => Some(String::from_utf8(if is_vault {
                self.vault_key
                    .as_ref()
                    .unwrap()
                    .decrypt(&b, b"vault_source_title")?
            } else {
                self.keys.decrypt(&b, b"source_title")?
            })?),
            None => None,
        };

        let mut stmt = self.conn.prepare(
            "SELECT id, format_kind, format_hash, byte_len, blob_rel_path, mime_enc
             FROM clip_formats WHERE clip_id = ?1;",
        )?;
        let formats = stmt
            .query_map(params![cid], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<Vec<u8>>>(5)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter_map(|(fid, fk_s, fh_v, blen, rel, mime_enc)| {
                let kind = FormatKind::from_str_id(&fk_s)?;
                let mut fh = [0u8; 32];
                if fh_v.len() == 32 {
                    fh.copy_from_slice(&fh_v);
                }
                let mime = match mime_enc {
                    Some(b) => {
                        let maad = format!("mime:{cid}:{}", kind.as_str());
                        self.keys
                            .decrypt(&b, maad.as_bytes())
                            .ok()
                            .and_then(|pt| String::from_utf8(pt).ok())
                    }
                    None => None,
                };
                let is_inline = rel.is_empty();
                Some(FormatVariantMeta {
                    id: fid,
                    kind,
                    byte_len: blen as u64,
                    blob_rel_path: if is_inline { None } else { Some(rel) },
                    is_inline,
                    mime,
                    format_hash: DedupHash(fh),
                })
            })
            .collect();

        let mut dh = [0u8; 32];
        if hash_v.len() == 32 {
            dh.copy_from_slice(&hash_v);
        }

        Ok(Some(ClipItemMeta {
            id: ClipId(cid),
            semantic_kind: SemanticKind::from_str_id(&sem_s),
            content_hash: DedupHash(dh),
            copy_count,
            primary_byte_len: primary_byte_len as u64,
            source_exe,
            source_title,
            created_at,
            last_copied_at,
            last_used_at,
            pinned: pinned_i != 0,
            retention_class,
            formats,
        }))
    }

    /// Lazy decryption of a single format variant payload.
    /// Automatically enforces Vault key separation.
    pub fn read_variant_plaintext(
        &self,
        clip_id: ClipId,
        variant: &FormatVariantMeta,
    ) -> Result<Vec<u8>, StorageError> {
        let rc_s: String = self.conn.query_row(
            "SELECT retention_class FROM clips WHERE id = ?1;",
            params![clip_id.0],
            |r| r.get(0),
        )?;
        let enc = if variant.is_inline {
            let inline_opt: Option<Vec<u8>> = self.conn.query_row(
                "SELECT inline_enc FROM clip_formats WHERE id = ?1;",
                params![variant.id],
                |r| r.get(0),
            )?;
            inline_opt.ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::NotFound, "missing inline payload")
            })?
        } else {
            let rel = variant.blob_rel_path.as_deref().unwrap_or("");
            self.blobs.read(rel)?
        };
        if RetentionClass::from_str_id(&rc_s) == RetentionClass::Vault {
            let vk = self.vault_key.as_ref().ok_or(StorageError::VaultLocked)?;
            let aad = format!("vault_blob:{}:{}", clip_id.0, variant.kind.as_str());
            Ok(vk.decrypt(&enc, aad.as_bytes())?)
        } else {
            let aad = format!("blob:{}:{}", clip_id.0, variant.kind.as_str());
            Ok(self.keys.decrypt(&enc, aad.as_bytes())?)
        }
    }

    /// Runs pinned-exempt retention and deletes pruned rows + encrypted blobs.
    pub fn apply_retention(
        &mut self,
        now_ms: i64,
        policy: &RetentionPolicy,
    ) -> Result<usize, StorageError> {
        let candidates = {
            let mut stmt = self.conn.prepare(
                "SELECT c.id, c.pinned, c.last_copied_at,
                        COALESCE(SUM(f.byte_len), 0) AS total_bytes
                 FROM clips c
                 LEFT JOIN clip_formats f ON f.clip_id = c.id
                 WHERE c.retention_class != 'vault'
                 GROUP BY c.id;",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(RetentionCandidate {
                    id: r.get(0)?,
                    pinned: r.get::<_, i64>(1)? != 0,
                    last_copied_at: r.get(2)?,
                    total_bytes: r.get::<_, i64>(3)? as u64,
                })
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };

        let to_prune = select_items_to_prune(candidates, now_ms, policy);
        if to_prune.is_empty() {
            return Ok(0);
        }

        let mut blobs_to_delete = Vec::new();
        let tx = self.conn.transaction()?;
        for id in &to_prune {
            let mut stmt =
                tx.prepare("SELECT blob_rel_path FROM clip_formats WHERE clip_id = ?1 AND blob_rel_path != '';")?;
            let paths = stmt
                .query_map(params![id], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            blobs_to_delete.extend(paths);
            drop(stmt);
            tx.execute("DELETE FROM clips WHERE id = ?1;", params![id])?;
        }
        tx.commit()?;

        for rel in blobs_to_delete {
            self.blobs.delete_quiet(&rel);
        }
        Ok(to_prune.len())
    }

    /// Cleans up orphan blobs and leftover `.tmp` files after a hard crash.
    pub fn reconcile_orphans(&self) -> Result<usize, StorageError> {
        let mut stmt = self
            .conn
            .prepare("SELECT blob_rel_path FROM clip_formats WHERE blob_rel_path != '';")?;
        let referenced: HashSet<String> = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<HashSet<_>, _>>()?;
        Ok(self.blobs.cleanup_orphans(&referenced)?)
    }

    /// Builds a bounded Tier 1 search index by batched reads of encrypted 256 B
    /// search projections in SQLite (zero external blob file opens).
    /// Vault items are strictly excluded from the normal search index.
    pub fn build_bounded_index(&self, max_items: usize) -> Result<BoundedSearchIndex, StorageError> {
        let mut index = BoundedSearchIndex::new(DEFAULT_INDEX_BYTE_CAP, max_items);
        let mut stmt = self.conn.prepare(
            "SELECT id, semantic_kind, source_exe_enc, pinned, last_copied_at, search_proj_enc
             FROM clips
             WHERE retention_class != 'vault'
             ORDER BY last_copied_at DESC
             LIMIT ?1;",
        )?;

        let rows = stmt.query_map(params![max_items as i64], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<Vec<u8>>>(2)?,
                r.get::<_, i64>(3)? != 0,
                r.get::<_, i64>(4)?,
                r.get::<_, Option<Vec<u8>>>(5)?,
            ))
        })?;

        for row in rows {
            let (id, sem_s, exe_enc, pinned, last_copied_at, proj_enc) = row?;
            let exe = match exe_enc {
                Some(b) => self
                    .keys
                    .decrypt(&b, b"source_exe")
                    .ok()
                    .and_then(|pt| String::from_utf8(pt).ok()),
                None => None,
            };
            let folded_preview = match proj_enc {
                Some(enc) => {
                    let pt = self.keys.decrypt(&enc, b"search_proj_v1")?;
                    String::from_utf8_lossy(&pt).into_owned()
                }
                None => String::new(),
            };
            index.upsert(
                ClipId(id),
                &folded_preview,
                SemanticKind::from_str_id(&sem_s),
                exe.as_deref(),
                pinned,
                last_copied_at,
            );
        }

        Ok(index)
    }

    pub fn count_clips(&self) -> Result<usize, StorageError> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM clips;", [], |r| r.get(0))?;
        Ok(count as usize)
    }

    pub fn list_recent_ids(&self, limit: usize) -> Result<Vec<ClipId>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT id FROM clips WHERE retention_class != 'vault' ORDER BY last_copied_at DESC LIMIT ?1;",
        )?;
        let ids = stmt
            .query_map(params![limit as i64], |r| Ok(ClipId(r.get(0)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ids)
    }

    /// Saves manual ordering atomically without mutating `created_at` or `last_used_at`.
    pub fn save_manual_order(&mut self, ordered_ids: &[ClipId]) -> Result<(), StorageError> {
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare("UPDATE clips SET manual_order = ?1 WHERE id = ?2;")?;
            for (pos, cid) in ordered_ids.iter().enumerate() {
                stmt.execute(params![pos as i64, cid.0])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Clears all manual order positions so items revert cleanly to default timestamp ordering.
    pub fn reset_manual_order(&mut self) -> Result<(), StorageError> {
        self.conn.execute("UPDATE clips SET manual_order = NULL;", [])?;
        Ok(())
    }

    /// Loads persisted manual order mappings (`ClipId -> position`).
    pub fn load_manual_order(&self) -> Result<std::collections::HashMap<ClipId, i64>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, manual_order FROM clips WHERE manual_order IS NOT NULL;",
        )?;
        let mut map = std::collections::HashMap::new();
        let rows = stmt.query_map([], |r| Ok((ClipId(r.get(0)?), r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (cid, pos) = row?;
            map.insert(cid, pos);
        }
        Ok(map)
    }

    /// Saves snippet manual ordering atomically.
    pub fn save_snippet_order(&mut self, ordered_ids: &[i64]) -> Result<(), StorageError> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM snippet_order;", [])?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO snippet_order(snippet_id, position) VALUES (?1, ?2);",
            )?;
            for (pos, sid) in ordered_ids.iter().enumerate() {
                stmt.execute(params![sid, pos as i64])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Loads persisted snippet IDs in manual order.
    pub fn load_snippet_order(&self) -> Result<Vec<i64>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT snippet_id FROM snippet_order ORDER BY position ASC;",
        )?;
        let ids = stmt
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ids)
    }

    /// Updates `last_used_at` when an item is explicitly pasted (does not touch `manual_order`).
    pub fn mark_clip_used(&mut self, id: ClipId, now_ms: i64) -> Result<(), StorageError> {
        self.conn.execute(
            "UPDATE clips SET last_used_at = ?1 WHERE id = ?2;",
            params![now_ms, id.0],
        )?;
        Ok(())
    }

    pub fn delete_clip(&mut self, id: ClipId) -> Result<bool, StorageError> {
        let mut blobs_to_delete = Vec::new();
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "SELECT blob_rel_path FROM clip_formats WHERE clip_id = ?1 AND blob_rel_path != '';",
            )?;
            let paths = stmt
                .query_map(params![id.0], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            blobs_to_delete.extend(paths);
        }
        let rows = tx.execute("DELETE FROM clips WHERE id = ?1;", params![id.0])?;
        tx.commit()?;
        for rel in blobs_to_delete {
            self.blobs.delete_quiet(&rel);
        }
        Ok(rows > 0)
    }

    /// Cancellable Tier 2 deep search over decrypted full Unicode payloads.
    /// Excludes Vault items and skips IDs already returned by Tier 1.
    pub fn search_deep_decrypted(
        &self,
        query: &crate::core::search::SearchQuery,
        already_matched: &[ClipId],
        cancel: &std::sync::atomic::AtomicBool,
        limit: usize,
    ) -> Result<Vec<crate::core::search::SearchHit>, StorageError> {
        use std::sync::atomic::Ordering;
        if query.terms.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare(
            "SELECT c.id, c.semantic_kind, c.pinned, f.id, f.blob_rel_path, f.inline_enc
             FROM clips c
             JOIN clip_formats f ON f.clip_id = c.id AND f.format_kind = 'unicode'
             WHERE c.retention_class != 'vault'
             ORDER BY c.last_copied_at DESC;",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                ClipId(r.get(0)?),
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)? != 0,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<Vec<u8>>>(5)?,
            ))
        })?;

        let mut hits = Vec::new();
        for row in rows {
            if cancel.load(Ordering::Relaxed) || hits.len() >= limit {
                break;
            }
            let (cid, sem_s, pinned, blob_rel, inline_enc) = row?;
            if already_matched.contains(&cid) {
                continue;
            }
            if let Some(ft) = query.filter_type {
                if SemanticKind::from_str_id(&sem_s) != ft {
                    continue;
                }
            }
            if let Some(fp) = query.filter_pinned {
                if pinned != fp {
                    continue;
                }
            }
            let enc = if let Some(b) = inline_enc {
                b
            } else if let Some(rel) = blob_rel.filter(|r| !r.is_empty()) {
                match self.blobs.read(&rel) {
                    Ok(b) => b,
                    Err(_) => continue,
                }
            } else {
                continue;
            };
            let aad = format!("blob:{}:unicode", cid.0);
            let Ok(pt) = self.keys.decrypt(&enc, aad.as_bytes()) else {
                continue;
            };
            let text = String::from_utf8_lossy(&pt);
            let folded = fold_vietnamese_ascii(&text);
            if query.terms.iter().all(|t| folded.contains(t.as_str())) {
                hits.push(crate::core::search::SearchHit {
                    id: cid,
                    tier: crate::core::search::SearchTier::Tier2DeepDecrypted,
                    score: if pinned { 60 } else { 20 },
                });
            }
        }
        Ok(hits)
    }

    fn compute_clip_dedup_hash(&self, variants: &[FormatVariantInput]) -> [u8; 32] {
        // Dedup by canonical Unicode text when present so copying the same text
        // from plain vs rich sources stacks instead of fragmenting, while richer
        // formats are still attached to the same item.
        if let Some(u) = variants.iter().find(|v| v.kind == FormatKind::UnicodeText) {
            return self.keys.dedup_hash(&u.bytes);
        }
        let primary = variants
            .iter()
            .max_by_key(|v| v.kind.richness_rank())
            .expect("non-empty");
        self.keys.dedup_hash(&primary.bytes)
    }
}

fn random_blob_name() -> String {
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    let mut s = String::with_capacity(36);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(s, "{b:02x}");
    }
    s.push_str(".bin");
    s
}
