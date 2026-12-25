use crate::core::domain::ClipId;

/// RAM-only clipboard entry that never touches SQLite, blobs, or search indexes on disk.
#[derive(Debug, Clone)]
pub struct EphemeralEntry {
    pub id: ClipId,
    pub bytes: Vec<u8>,
    pub mime: Option<String>,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
}

pub struct EphemeralStore {
    next_id: i64,
    max_items: usize,
    entries: Vec<EphemeralEntry>,
}

impl EphemeralStore {
    pub fn new(max_items: usize) -> Self {
        Self {
            next_id: -1, // negative IDs distinguish RAM-only items from persisted DB IDs
            max_items,
            entries: Vec::new(),
        }
    }

    pub fn insert(
        &mut self,
        bytes: Vec<u8>,
        mime: Option<String>,
        now_ms: i64,
        ttl_ms: i64,
    ) -> ClipId {
        self.sweep_expired(now_ms);
        if self.entries.len() >= self.max_items {
            self.entries.remove(0);
        }
        let id = ClipId(self.next_id);
        self.next_id -= 1;
        self.entries.push(EphemeralEntry {
            id,
            bytes,
            mime,
            created_at_ms: now_ms,
            expires_at_ms: now_ms.saturating_add(ttl_ms),
        });
        id
    }

    pub fn get(&mut self, id: ClipId, now_ms: i64) -> Option<&EphemeralEntry> {
        self.sweep_expired(now_ms);
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn remove(&mut self, id: ClipId) -> bool {
        if let Some(pos) = self.entries.iter().position(|e| e.id == id) {
            let mut removed = self.entries.swap_remove(pos);
            zeroize_vec(&mut removed.bytes);
            true
        } else {
            false
        }
    }

    /// Removes and overwrites expired RAM-only entries.
    pub fn sweep_expired(&mut self, now_ms: i64) -> usize {
        let mut removed = 0usize;
        let mut i = 0;
        while i < self.entries.len() {
            if self.entries[i].expires_at_ms <= now_ms {
                let mut e = self.entries.swap_remove(i);
                zeroize_vec(&mut e.bytes);
                removed += 1;
            } else {
                i += 1;
            }
        }
        removed
    }

    pub fn clear(&mut self) {
        for e in &mut self.entries {
            zeroize_vec(&mut e.bytes);
        }
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl Drop for EphemeralStore {
    fn drop(&mut self) {
        self.clear();
    }
}

fn zeroize_vec(buf: &mut Vec<u8>) {
    use zeroize::Zeroize;
    buf.zeroize();
}
