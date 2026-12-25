use crate::core::domain::{ClipId, SemanticKind};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

/// Default byte cap for the Tier 1 in-memory instant acceleration index.
pub const DEFAULT_INDEX_BYTE_CAP: usize = 256;

/// UTF-8 safe truncation: never splits a multi-byte Vietnamese character.
pub fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Folds Vietnamese diacritics and lowercases for diacritic-insensitive search.
pub fn fold_vietnamese_ascii(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let mapped = match c {
            'à' | 'á' | 'ạ' | 'ả' | 'ã' | 'â' | 'ầ' | 'ấ' | 'ậ' | 'ẩ' | 'ẫ' | 'ă' | 'ằ'
            | 'ắ' | 'ặ' | 'ẳ' | 'ẵ' | 'À' | 'Á' | 'Ạ' | 'Ả' | 'Ã' | 'Â' | 'Ầ' | 'Ấ'
            | 'Ậ' | 'Ẩ' | 'Ẫ' | 'Ă' | 'Ằ' | 'Ắ' | 'Ặ' | 'Ẳ' | 'Ẵ' => 'a',
            'è' | 'é' | 'ẹ' | 'ẻ' | 'ẽ' | 'ê' | 'ề' | 'ế' | 'ệ' | 'ể' | 'ễ' | 'È' | 'É'
            | 'Ẹ' | 'Ẻ' | 'Ẽ' | 'Ê' | 'Ề' | 'Ế' | 'Ệ' | 'Ể' | 'Ễ' => 'e',
            'ì' | 'í' | 'ị' | 'ỉ' | 'ĩ' | 'Ì' | 'Í' | 'Ị' | 'Ỉ' | 'Ĩ' => 'i',
            'ò' | 'ó' | 'ọ' | 'ỏ' | 'õ' | 'ô' | 'ồ' | 'ố' | 'ộ' | 'ổ' | 'ỗ' | 'ơ' | 'ờ'
            | 'ớ' | 'ợ' | 'ở' | 'ỡ' | 'Ò' | 'Ó' | 'Ọ' | 'Ỏ' | 'Õ' | 'Ô' | 'Ồ' | 'Ố'
            | 'Ộ' | 'Ổ' | 'Ỗ' | 'Ơ' | 'Ờ' | 'Ớ' | 'Ợ' | 'Ở' | 'Ỡ' => 'o',
            'ù' | 'ú' | 'ụ' | 'ủ' | 'ũ' | 'ư' | 'ừ' | 'ứ' | 'ự' | 'ử' | 'ữ' | 'Ù' | 'Ú'
            | 'Ụ' | 'Ủ' | 'Ũ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ự' | 'Ử' | 'Ữ' => 'u',
            'ỳ' | 'ý' | 'ỵ' | 'ỷ' | 'ỹ' | 'Ỳ' | 'Ý' | 'Ỵ' | 'Ỷ' | 'Ỹ' => 'y',
            'đ' | 'Đ' => 'd',
            other => {
                for lc in other.to_lowercase() {
                    out.push(lc);
                }
                continue;
            }
        };
        out.push(mapped);
    }
    out
}

#[derive(Debug, Clone, Default)]
pub struct SearchQuery {
    pub terms: Vec<String>, // folded lowercase terms
    pub filter_type: Option<SemanticKind>,
    pub filter_app: Option<String>,
    pub filter_pinned: Option<bool>,
}

impl SearchQuery {
    pub fn parse(raw: &str) -> Self {
        let mut q = SearchQuery::default();
        for token in raw.split_whitespace() {
            if let Some(v) = token.strip_prefix("type:") {
                q.filter_type = Some(SemanticKind::from_str_id(&v.to_ascii_lowercase()));
            } else if let Some(v) = token.strip_prefix("app:") {
                q.filter_app = Some(v.to_ascii_lowercase());
            } else if let Some(v) = token.strip_prefix("pinned:") {
                q.filter_pinned = match v.to_ascii_lowercase().as_str() {
                    "true" | "1" | "yes" => Some(true),
                    "false" | "0" | "no" => Some(false),
                    _ => None,
                };
            } else {
                let folded = fold_vietnamese_ascii(token);
                if !folded.is_empty() {
                    q.terms.push(folded);
                }
            }
        }
        q
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchTier {
    /// Instant bounded in-memory index (<= 256 B per item).
    Tier1BoundedIndex,
    /// Cancellable background scan over decrypted full payloads (implemented in P5).
    Tier2DeepDecrypted,
}

#[derive(Debug, Clone)]
pub struct SearchHit {
    pub id: ClipId,
    pub tier: SearchTier,
    pub score: i32,
}

/// Extensible interface for Tier 2 cancellable deep search (P5 implementation).
pub trait DeepSearchProvider {
    fn search_deep(
        &self,
        query: &SearchQuery,
        already_matched: &[ClipId],
        cancel: &AtomicBool,
        limit: usize,
    ) -> Vec<SearchHit>;
}

struct IndexedEntry {
    id: ClipId,
    folded_preview: String,
    semantic_kind: SemanticKind,
    source_exe_lower: Option<String>,
    pinned: bool,
    last_copied_at: i64,
    is_truncated: bool,
}

/// Bounded Tier 1 in-memory search index with O(1) id lookup for rebuilds.
pub struct BoundedSearchIndex {
    entries: Vec<IndexedEntry>,
    id_index: HashMap<ClipId, usize>,
    byte_cap: usize,
    total_string_bytes: usize,
    max_items: usize,
}

impl BoundedSearchIndex {
    pub fn new(byte_cap: usize, max_items: usize) -> Self {
        Self {
            entries: Vec::new(),
            id_index: HashMap::new(),
            byte_cap,
            total_string_bytes: 0,
            max_items,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn estimated_bytes(&self) -> usize {
        self.total_string_bytes
            + self.entries.capacity() * std::mem::size_of::<IndexedEntry>()
            + self.id_index.capacity() * (std::mem::size_of::<ClipId>() + std::mem::size_of::<usize>() + 1)
    }

    pub fn has_truncated_entries(&self) -> bool {
        self.entries.iter().any(|e| e.is_truncated)
    }

    /// Incrementally inserts or updates an entry in O(1) while enforcing byte and item caps.
    pub fn upsert(
        &mut self,
        id: ClipId,
        raw_text: &str,
        semantic_kind: SemanticKind,
        source_exe: Option<&str>,
        pinned: bool,
        last_copied_at: i64,
    ) {
        let is_truncated = raw_text.len() > self.byte_cap;
        let sliced = truncate_utf8_bytes(raw_text, self.byte_cap);
        let folded_preview = fold_vietnamese_ascii(sliced);
        let source_exe_lower = source_exe.map(|s| s.to_ascii_lowercase());

        if let Some(&pos) = self.id_index.get(&id) {
            self.total_string_bytes -= self.entries[pos].folded_preview.capacity();
            self.total_string_bytes += folded_preview.capacity();
            self.entries[pos] = IndexedEntry {
                id,
                folded_preview,
                semantic_kind,
                source_exe_lower,
                pinned,
                last_copied_at,
                is_truncated,
            };
            return;
        }

        // Enforce max item budget (evict oldest unpinned entry first).
        if self.entries.len() >= self.max_items {
            if let Some(evict_pos) = self
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| !e.pinned)
                .min_by_key(|(_, e)| e.last_copied_at)
                .map(|(idx, _)| idx)
            {
                let removed = self.entries.swap_remove(evict_pos);
                self.id_index.remove(&removed.id);
                self.total_string_bytes -= removed.folded_preview.capacity();
                if evict_pos < self.entries.len() {
                    let moved_id = self.entries[evict_pos].id;
                    self.id_index.insert(moved_id, evict_pos);
                }
            }
        }

        self.total_string_bytes += folded_preview.capacity();
        let new_pos = self.entries.len();
        self.entries.push(IndexedEntry {
            id,
            folded_preview,
            semantic_kind,
            source_exe_lower,
            pinned,
            last_copied_at,
            is_truncated,
        });
        self.id_index.insert(id, new_pos);
    }

    pub fn remove(&mut self, id: ClipId) {
        if let Some(pos) = self.id_index.remove(&id) {
            let removed = self.entries.swap_remove(pos);
            self.total_string_bytes -= removed.folded_preview.capacity();
            if pos < self.entries.len() {
                let moved_id = self.entries[pos].id;
                self.id_index.insert(moved_id, pos);
            }
        }
    }

    /// Runs Tier 1 instant search against the bounded folded index.
    pub fn search(&self, query: &SearchQuery, limit: usize) -> Vec<SearchHit> {
        let mut hits = Vec::new();
        for e in &self.entries {
            if let Some(ft) = query.filter_type {
                if e.semantic_kind != ft {
                    continue;
                }
            }
            if let Some(fp) = query.filter_pinned {
                if e.pinned != fp {
                    continue;
                }
            }
            if let Some(ref fa) = query.filter_app {
                match &e.source_exe_lower {
                    Some(exe) if exe.contains(fa.as_str()) => {}
                    _ => continue,
                }
            }

            let mut matched = true;
            let mut score = if e.pinned { 50 } else { 0 };
            for term in &query.terms {
                if let Some(idx) = e.folded_preview.find(term.as_str()) {
                    score += 100 - (idx.min(80) as i32);
                } else {
                    matched = false;
                    break;
                }
            }

            if matched {
                hits.push(SearchHit {
                    id: e.id,
                    tier: SearchTier::Tier1BoundedIndex,
                    score,
                });
            }
        }

        hits.sort_by(|a, b| b.score.cmp(&a.score));
        hits.truncate(limit);
        hits
    }

    /// Helper demonstrating the two-tier contract; returns Tier 1 immediately,
    /// then invokes the optional Tier 2 deep provider if not cancelled.
    pub fn search_two_tier(
        &self,
        query: &SearchQuery,
        limit: usize,
        deep: Option<&dyn DeepSearchProvider>,
        cancel: &AtomicBool,
    ) -> Vec<SearchHit> {
        let mut results = self.search(query, limit);
        if results.len() < limit && !cancel.load(Ordering::Relaxed) {
            if let Some(provider) = deep {
                let seen: Vec<ClipId> = results.iter().map(|h| h.id).collect();
                let extra = provider.search_deep(query, &seen, cancel, limit - results.len());
                results.extend(extra);
            }
        }
        results
    }
}
