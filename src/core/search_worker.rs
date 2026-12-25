use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Tracks query generation IDs so background Tier 2 deep search results
/// never overwrite results from a newer search query.
pub struct SearchGeneration {
    current: AtomicU64,
    cancel_flag: AtomicBool,
}

impl Default for SearchGeneration {
    fn default() -> Self {
        Self::new()
    }
}

impl SearchGeneration {
    pub fn new() -> Self {
        Self {
            current: AtomicU64::new(0),
            cancel_flag: AtomicBool::new(false),
        }
    }

    /// Starts a new query generation and signals previous workers to cancel.
    pub fn begin_next(&self) -> u64 {
        self.cancel_flag.store(true, Ordering::SeqCst);
        let next = self.current.fetch_add(1, Ordering::SeqCst) + 1;
        self.cancel_flag.store(false, Ordering::SeqCst);
        next
    }

    pub fn is_current(&self, gen_id: u64) -> bool {
        self.current.load(Ordering::SeqCst) == gen_id
    }

    pub fn cancel_flag(&self) -> &AtomicBool {
        &self.cancel_flag
    }
}
