/// Retention policy protecting pinned items while enforcing safe hard caps.
#[derive(Debug, Clone)]
pub struct RetentionPolicy {
    pub max_age_ms: i64,
    pub max_unpinned_items: usize,
    pub max_unpinned_bytes: u64,
    /// Hard safety ceiling even for pinned items (prevents unbounded disk exhaustion).
    pub max_total_bytes_hard_cap: u64,
}

impl Default for RetentionPolicy {
    fn default() -> Self {
        const DAY_MS: i64 = 24 * 60 * 60 * 1000;
        Self {
            max_age_ms: 90 * DAY_MS,
            max_unpinned_items: 10_000,
            max_unpinned_bytes: 2 * 1024 * 1024 * 1024, // 2 GiB
            max_total_bytes_hard_cap: 5 * 1024 * 1024 * 1024, // 5 GiB
        }
    }
}

#[derive(Debug, Clone)]
pub struct RetentionCandidate {
    pub id: i64,
    pub pinned: bool,
    pub last_copied_at: i64,
    pub total_bytes: u64,
}

/// Returns item IDs to prune, exempting pinned items unless hard byte cap is breached.
pub fn select_items_to_prune(
    mut candidates: Vec<RetentionCandidate>,
    now_ms: i64,
    policy: &RetentionPolicy,
) -> Vec<i64> {
    let mut to_prune = Vec::new();
    let cutoff = now_ms.saturating_sub(policy.max_age_ms);

    // Sort newest first so we keep recent items when enforcing count/size caps.
    candidates.sort_by(|a, b| b.last_copied_at.cmp(&a.last_copied_at));

    let mut kept_unpinned_count = 0usize;
    let mut kept_unpinned_bytes = 0u64;
    let mut kept_total_bytes = 0u64;

    for c in candidates {
        if c.pinned {
            if kept_total_bytes.saturating_add(c.total_bytes) > policy.max_total_bytes_hard_cap {
                to_prune.push(c.id);
            } else {
                kept_total_bytes = kept_total_bytes.saturating_add(c.total_bytes);
            }
            continue;
        }

        let too_old = c.last_copied_at < cutoff;
        let over_count = kept_unpinned_count >= policy.max_unpinned_items;
        let over_bytes = kept_unpinned_bytes.saturating_add(c.total_bytes) > policy.max_unpinned_bytes;
        let over_hard = kept_total_bytes.saturating_add(c.total_bytes) > policy.max_total_bytes_hard_cap;

        if too_old || over_count || over_bytes || over_hard {
            to_prune.push(c.id);
        } else {
            kept_unpinned_count += 1;
            kept_unpinned_bytes = kept_unpinned_bytes.saturating_add(c.total_bytes);
            kept_total_bytes = kept_total_bytes.saturating_add(c.total_bytes);
        }
    }

    to_prune
}
