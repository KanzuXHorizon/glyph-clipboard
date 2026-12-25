use rusqlite::Connection;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

pub const CURRENT_SCHEMA_VERSION: i64 = 4;

#[derive(Debug, Error)]
pub enum MigrationError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("database integrity check failed; backed up to {backup_path}")]
    CorruptBackedUp { backup_path: PathBuf },
    #[error("unsupported future schema version: {0}")]
    UnsupportedFutureVersion(i64),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}

/// Checks SQLite integrity before opening normally.
/// Never silently deletes or resets a corrupted database.
pub fn verify_or_backup_corrupt(db_path: &Path) -> Result<(), MigrationError> {
    if !db_path.exists() {
        return Ok(());
    }
    let check_res = Connection::open(db_path)
        .and_then(|conn| conn.query_row("PRAGMA quick_check;", [], |r| r.get::<_, String>(0)));
    match check_res {
        Ok(status) if status.eq_ignore_ascii_case("ok") => Ok(()),
        _ => {
            let ts = chrono::Utc::now().timestamp_millis();
            let backup = db_path.with_extension(format!("db.corrupt-{ts}.bak"));
            fs::copy(db_path, &backup)?;
            Err(MigrationError::CorruptBackedUp {
                backup_path: backup,
            })
        }
    }
}

pub fn apply_migrations(conn: &mut Connection) -> Result<(), MigrationError> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;
         PRAGMA synchronous = NORMAL;
         CREATE TABLE IF NOT EXISTS meta (
             key TEXT PRIMARY KEY,
             value TEXT NOT NULL
         );",
    )?;

    let version: i64 = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version';",
            [],
            |r| r.get::<_, String>(0),
        )
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);

    if version > CURRENT_SCHEMA_VERSION {
        return Err(MigrationError::UnsupportedFutureVersion(version));
    }

    if version < 1 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS clips (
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
            CREATE INDEX IF NOT EXISTS idx_clips_last_copied ON clips(last_copied_at DESC);
            CREATE TABLE IF NOT EXISTS clip_formats (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                clip_id INTEGER NOT NULL REFERENCES clips(id) ON DELETE CASCADE,
                format_kind TEXT NOT NULL,
                format_hash BLOB NOT NULL,
                byte_len INTEGER NOT NULL,
                blob_rel_path TEXT NOT NULL,
                mime_enc BLOB,
                UNIQUE(clip_id, format_kind)
            );
            CREATE INDEX IF NOT EXISTS idx_formats_clip_id ON clip_formats(clip_id);
            INSERT OR REPLACE INTO meta(key, value) VALUES('schema_version', '1');",
        )?;
        tx.commit()?;
    }

    if version < 2 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "ALTER TABLE clips ADD COLUMN retention_class TEXT NOT NULL DEFAULT 'history';
             UPDATE clips SET retention_class = 'pinned' WHERE pinned = 1;
             ALTER TABLE clip_formats ADD COLUMN key_version INTEGER NOT NULL DEFAULT 1;
             CREATE INDEX IF NOT EXISTS idx_clips_retention_class ON clips(retention_class);
             INSERT OR REPLACE INTO meta(key, value) VALUES('schema_version', '2');",
        )?;
        tx.commit()?;
    }

    if version < 3 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "ALTER TABLE clips ADD COLUMN search_proj_enc BLOB;
             ALTER TABLE clip_formats ADD COLUMN inline_enc BLOB;
             INSERT OR REPLACE INTO meta(key, value) VALUES('schema_version', '3');",
        )?;
        tx.commit()?;
    }

    if version < 4 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "ALTER TABLE clips ADD COLUMN manual_order INTEGER;
             CREATE TABLE IF NOT EXISTS snippet_order (
                 snippet_id INTEGER PRIMARY KEY,
                 position INTEGER NOT NULL
             );
             INSERT OR REPLACE INTO meta(key, value) VALUES('schema_version', '4');",
        )?;
        tx.commit()?;
    }

    Ok(())
}
