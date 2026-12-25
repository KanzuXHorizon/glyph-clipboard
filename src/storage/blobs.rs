use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Manages encrypted blob files on disk with atomic writes and orphan cleanup.
pub struct BlobStore {
    root: PathBuf,
}

impl BlobStore {
    pub fn new(root: PathBuf) -> std::io::Result<Self> {
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn full_path(&self, rel_name: &str) -> PathBuf {
        self.root.join(rel_name)
    }

    /// Writes encrypted bytes atomically (temp file + fsync + rename).
    pub fn write_atomic(&self, rel_name: &str, data: &[u8]) -> std::io::Result<PathBuf> {
        let final_path = self.full_path(rel_name);
        let tmp_path = self.root.join(format!("{rel_name}.tmp"));
        {
            let mut file = File::create(&tmp_path)?;
            file.write_all(data)?;
            file.sync_all()?;
        }
        fs::rename(&tmp_path, &final_path)?;
        Ok(final_path)
    }

    pub fn read(&self, rel_name: &str) -> std::io::Result<Vec<u8>> {
        fs::read(self.full_path(rel_name))
    }

    pub fn delete_quiet(&self, rel_name: &str) {
        let _ = fs::remove_file(self.full_path(rel_name));
    }

    /// Deletes any `.tmp` leftovers and any blob file not referenced by SQLite.
    pub fn cleanup_orphans(&self, referenced_rel_names: &HashSet<String>) -> std::io::Result<usize> {
        let mut removed = 0usize;
        if !self.root.exists() {
            return Ok(0);
        }
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let is_tmp = name.ends_with(".tmp");
            if is_tmp || !referenced_rel_names.contains(&name) {
                if fs::remove_file(entry.path()).is_ok() {
                    removed += 1;
                }
            }
        }
        Ok(removed)
    }
}
