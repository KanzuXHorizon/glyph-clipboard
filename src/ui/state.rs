use crate::core::domain::{ClipId, SemanticKind};
use crate::core::notification::NotificationManager;
use crate::core::search::{fold_vietnamese_ascii, SearchQuery};
use crate::core::snippets::{starter_snippets, SnippetTemplate};
use crate::ui::theme::{Density, ThemeMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvocationMode {
    /// Opened via Win+V: single-click copies and requests immediate paste.
    HotkeyQuickPaste,
    /// Opened via system tray: single-click selects; explicit Paste or double-click pastes.
    TrayBrowse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    History,
    Pinned,
    Snippets,
    Vault,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteMode {
    Preferred,
    PlainText,
    CopyOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortMode {
    RecentlyCopied,
    RecentlyUsed,
    OldestFirst,
    Manual,
    ContentType,
}

impl SortMode {
    pub fn label(self) -> &'static str {
        match self {
            SortMode::RecentlyCopied => "Recent",
            SortMode::RecentlyUsed => "Used",
            SortMode::OldestFirst => "Oldest",
            SortMode::Manual => "Manual order",
            SortMode::ContentType => "Type",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            SortMode::RecentlyCopied => "recently_copied",
            SortMode::RecentlyUsed => "recently_used",
            SortMode::OldestFirst => "oldest_first",
            SortMode::Manual => "manual",
            SortMode::ContentType => "content_type",
        }
    }

    pub fn from_str_id(s: &str) -> Self {
        match s {
            "recently_used" => SortMode::RecentlyUsed,
            "oldest_first" => SortMode::OldestFirst,
            "manual" => SortMode::Manual,
            "content_type" => SortMode::ContentType,
            _ => SortMode::RecentlyCopied,
        }
    }

    pub fn next(self) -> Self {
        match self {
            SortMode::RecentlyCopied => SortMode::RecentlyUsed,
            SortMode::RecentlyUsed => SortMode::OldestFirst,
            SortMode::OldestFirst => SortMode::Manual,
            SortMode::Manual => SortMode::ContentType,
            SortMode::ContentType => SortMode::RecentlyCopied,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeFilter {
    All,
    Text,
    Images,
    Links,
    Code,
}

impl TypeFilter {
    pub fn matches(self, kind: SemanticKind) -> bool {
        match self {
            TypeFilter::All => true,
            TypeFilter::Text => matches!(kind, SemanticKind::PlainText | SemanticKind::Unknown | SemanticKind::Path | SemanticKind::Files | SemanticKind::Color),
            TypeFilter::Images => kind == SemanticKind::Image,
            TypeFilter::Links => matches!(kind, SemanticKind::Url | SemanticKind::Email),
            TypeFilter::Code => matches!(kind, SemanticKind::Code | SemanticKind::Json),
        }
    }
}

/// Formats a millisecond Unix timestamp into a crisp human-readable relative label.
pub fn format_relative_time(ts_ms: i64, now_ms: i64) -> String {
    let diff_s = (now_ms - ts_ms).max(0) / 1000;
    if diff_s < 60 {
        "Just now".into()
    } else if diff_s < 3600 {
        format!("{}m ago", diff_s / 60)
    } else if diff_s < 86_400 {
        format!("{}h ago", diff_s / 3600)
    } else if diff_s < 172_800 {
        "Yesterday".into()
    } else {
        format!("{}d ago", diff_s / 86_400)
    }
}

/// Returns true when an item was copied within the last 15 minutes (highlighted in UI).
pub fn is_recent_15m(ts_ms: i64, now_ms: i64) -> bool {
    let diff_s = (now_ms - ts_ms).max(0) / 1000;
    diff_s < 15 * 60
}

/// Returns the timeline bucket label for grouping History items cleanly by time window.
pub fn timeline_bucket(ts_ms: i64, now_ms: i64) -> &'static str {
    let diff_s = (now_ms - ts_ms).max(0) / 1000;
    if diff_s < 15 * 60 {
        "LAST 15 MIN"
    } else if diff_s < 3600 {
        "LAST HOUR"
    } else if diff_s < 86_400 {
        "TODAY"
    } else if diff_s < 172_800 {
        "YESTERDAY"
    } else if diff_s < 7 * 86_400 {
        "THIS WEEK"
    } else {
        "EARLIER"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewLayout {
    List,
    Grid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewMode {
    SeparateWindow,
    Embedded,
}

#[derive(Debug, Clone)]
pub struct ImageViewState {
    pub zoom: f32,
    pub fit_to_window: bool,
    pub pan_x: f32,
    pub pan_y: f32,
    pub loading: bool,
    pub error: Option<String>,
}

impl Default for ImageViewState {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            fit_to_window: true,
            pan_x: 0.0,
            pan_y: 0.0,
            loading: false,
            error: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DragReorderState {
    pub item_id: ClipId,
    pub is_snippet: bool,
    pub snippet_id: i64,
    pub from_index: usize,
    pub hover_index: usize,
    pub origin_y: f32,
    pub current_y: f32,
    /// Becomes true only after pointer moves >= `DRAG_THRESHOLD_PX`.
    pub active: bool,
}

pub const DRAG_THRESHOLD_PX: f32 = 6.0;

#[derive(Debug, Clone)]
pub struct DisplayItem {
    pub id: ClipId,
    pub kind: SemanticKind,
    pub preview: String,
    pub detail: String,
    pub source_app: String,
    pub relative_time: String,
    pub copy_count: u32,
    pub paste_attempt_count: u32,
    pub byte_len: u64,
    pub pinned: bool,
    pub is_rich: bool,
    pub created_at: i64,
    pub last_copied_at: i64,
    pub last_used_at: i64,
    pub manual_order: Option<i64>,
    /// Decoded in-memory rounded RGBA thumbnail `(width, height, rgba_bytes)`.
    pub thumbnail: Option<(u32, u32, Vec<u8>)>,
}

#[derive(Debug, Clone)]
pub struct StatusNotice {
    pub text: String,
    pub is_error: bool,
}

#[derive(Debug, Clone)]
pub struct UndoDelete {
    pub item: DisplayItem,
    pub index: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewBehavior {
    Replace,
    OpenInNewTab,
    AlwaysNewTab,
}

#[derive(Debug, Clone)]
pub struct PreviewTab {
    pub clip_id: ClipId,
    pub edit_mode: bool,
    pub draft_text: String,
    pub image_view: ImageViewState,
}

pub const MAX_PREVIEW_TABS: usize = 5;

#[derive(Debug, Clone)]
pub struct GlyphUiState {
    pub invocation_mode: InvocationMode,
    pub theme: ThemeMode,
    pub density: Density,
    pub tab: ActiveTab,
    pub history_sort: SortMode,
    pub pinned_sort: SortMode,
    pub snippets_sort: SortMode,
    pub view_layout: ViewLayout,
    pub type_filter: TypeFilter,
    pub collapsed_buckets: std::collections::HashSet<&'static str>,
    pub preview_mode: PreviewMode,
    pub preview_always_on_top: bool,
    pub drag: Option<DragReorderState>,
    pub query: String,
    pub items: Vec<DisplayItem>,
    pub snippets: Vec<SnippetTemplate>,
    pub selected_id: Option<ClipId>,
    pub show_actions: bool,
    pub show_transforms: bool,
    pub show_preview: bool,
    pub preview_behavior: PreviewBehavior,
    pub preview_tabs: Vec<PreviewTab>,
    pub active_preview_tab: usize,
    pub code_font_size: u16,
    pub word_wrap: bool,
    pub json_tree_mode: bool,
    pub edit_mode: bool,
    pub draft_text: String,
    pub show_settings: bool,
    pub privacy_paused: bool,
    pub reduced_motion: bool,
    pub autostart_enabled: bool,
    pub replace_win_v: bool,
    pub vault_unlocked: bool,
    pub copied_item_id: Option<ClipId>,
    pub transform_preview: Option<(crate::core::transforms::TransformKind, String)>,
    pub status: Option<StatusNotice>,
    pub notifications: NotificationManager,
    pub undo_delete: Option<UndoDelete>,
    pub scroll_offset: usize,
    pub scroll_offset_y: f32,
    pub scroll_viewport_h: f32,
    pub pending_new_items: usize,
    pub page_size: usize,
    pub storage_path_label: Option<String>,
}

impl Default for GlyphUiState {
    fn default() -> Self {
        Self {
            invocation_mode: InvocationMode::TrayBrowse,
            theme: ThemeMode::Dark,
            density: Density::Compact,
            tab: ActiveTab::History,
            history_sort: SortMode::RecentlyCopied,
            pinned_sort: SortMode::Manual,
            snippets_sort: SortMode::Manual,
            view_layout: ViewLayout::List,
            type_filter: TypeFilter::All,
            collapsed_buckets: std::collections::HashSet::new(),
            preview_mode: PreviewMode::SeparateWindow,
            preview_always_on_top: false,
            drag: None,
            query: String::new(),
            items: Vec::new(),
            snippets: starter_snippets(),
            selected_id: None,
            show_actions: false,
            show_transforms: false,
            show_preview: false,
            preview_behavior: PreviewBehavior::OpenInNewTab,
            preview_tabs: Vec::new(),
            active_preview_tab: 0,
            code_font_size: 14,
            word_wrap: false,
            json_tree_mode: false,
            edit_mode: false,
            draft_text: String::new(),
            show_settings: false,
            privacy_paused: false,
            reduced_motion: false,
            autostart_enabled: false,
            replace_win_v: false,
            vault_unlocked: false,
            copied_item_id: None,
            transform_preview: None,
            status: None,
            notifications: NotificationManager::new(),
            undo_delete: None,
            scroll_offset: 0,
            scroll_offset_y: 0.0,
            scroll_viewport_h: 0.0,
            pending_new_items: 0,
            page_size: 7,
            storage_path_label: None,
        }
    }
}

impl GlyphUiState {
    pub fn with_items(items: Vec<DisplayItem>) -> Self {
        let selected_id = items.first().map(|i| i.id);
        Self {
            items,
            selected_id,
            ..Default::default()
        }
    }

    pub fn active_sort_mode(&self) -> SortMode {
        match self.tab {
            ActiveTab::History => self.history_sort,
            ActiveTab::Pinned => self.pinned_sort,
            ActiveTab::Snippets => self.snippets_sort,
            ActiveTab::Vault => SortMode::RecentlyCopied,
        }
    }

    pub fn set_active_sort_mode(&mut self, mode: SortMode) {
        match self.tab {
            ActiveTab::History => self.history_sort = mode,
            ActiveTab::Pinned => self.pinned_sort = mode,
            ActiveTab::Snippets => self.snippets_sort = mode,
            ActiveTab::Vault => {}
        }
    }

    pub fn can_reorder_manually(&self) -> bool {
        self.query.trim().is_empty() && self.active_sort_mode() == SortMode::Manual
    }

    pub fn type_filter_counts(&self) -> (usize, usize, usize, usize, usize) {
        let mut all = 0usize;
        let mut text = 0usize;
        let mut images = 0usize;
        let mut links = 0usize;
        let mut code = 0usize;
        for item in &self.items {
            match self.tab {
                ActiveTab::History => {}
                ActiveTab::Pinned if item.pinned => {}
                _ => continue,
            }
            all += 1;
            if TypeFilter::Text.matches(item.kind) {
                text += 1;
            }
            if TypeFilter::Images.matches(item.kind) {
                images += 1;
            }
            if TypeFilter::Links.matches(item.kind) {
                links += 1;
            }
            if TypeFilter::Code.matches(item.kind) {
                code += 1;
            }
        }
        (all, text, images, links, code)
    }

    pub fn filtered_items(&self) -> Vec<&DisplayItem> {
        let q = SearchQuery::parse(&self.query);
        let mut out: Vec<&DisplayItem> = self
            .items
            .iter()
            .filter(|item| match self.tab {
                ActiveTab::History => true,
                ActiveTab::Pinned => item.pinned,
                ActiveTab::Snippets => false,
                ActiveTab::Vault => false, // strictly separated from normal History items
            })
            .filter(|item| self.type_filter.matches(item.kind))
            .filter(|item| {
                if let Some(ft) = q.filter_type {
                    if item.kind != ft {
                        return false;
                    }
                }
                if let Some(fp) = q.filter_pinned {
                    if item.pinned != fp {
                        return false;
                    }
                }
                if let Some(ref fa) = q.filter_app {
                    if !item.source_app.to_ascii_lowercase().contains(fa.as_str()) {
                        return false;
                    }
                }
                if q.terms.is_empty() {
                    return true;
                }
                let hay = fold_vietnamese_ascii(&format!(
                    "{} {} {}",
                    item.preview, item.detail, item.source_app
                ));
                q.terms.iter().all(|t| hay.contains(t.as_str()))
            })
            .collect();

        match self.active_sort_mode() {
            SortMode::RecentlyCopied => {
                out.sort_by(|a, b| b.last_copied_at.cmp(&a.last_copied_at).then(b.id.0.cmp(&a.id.0)));
            }
            SortMode::RecentlyUsed => {
                out.sort_by(|a, b| b.last_used_at.cmp(&a.last_used_at).then(b.id.0.cmp(&a.id.0)));
            }
            SortMode::OldestFirst => {
                out.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.0.cmp(&b.id.0)));
            }
            SortMode::Manual => {
                out.sort_by(|a, b| match (a.manual_order, b.manual_order) {
                    (Some(ma), Some(mb)) => ma.cmp(&mb),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => b.last_copied_at.cmp(&a.last_copied_at),
                });
            }
            SortMode::ContentType => {
                out.sort_by(|a, b| {
                    a.kind
                        .as_str()
                        .cmp(b.kind.as_str())
                        .then(b.last_copied_at.cmp(&a.last_copied_at))
                });
            }
        }
        out
    }

    /// Smart live upsert for newly captured/re-copied clipboard events.
    /// - Existing ID: updates `last_copied_at`/`copy_count` while preserving `created_at`,
    ///   `pinned`, `manual_order`, and `last_used_at`.
    /// - New ID: inserts without disturbing open preview tabs, active drag, or search query.
    /// - When user is scrolled down (> 24 px), increments `pending_new_items` instead of jumping.
    pub fn upsert_live_item(&mut self, incoming: DisplayItem) {
        if let Some(existing) = self.items.iter_mut().find(|i| i.id == incoming.id) {
            existing.last_copied_at = incoming.last_copied_at;
            existing.copy_count = incoming.copy_count;
            existing.byte_len = incoming.byte_len;
            existing.preview = incoming.preview;
            existing.detail = incoming.detail;
            existing.source_app = incoming.source_app;
            existing.relative_time = incoming.relative_time;
            existing.is_rich = incoming.is_rich;
            if incoming.thumbnail.is_some() {
                existing.thumbnail = incoming.thumbnail;
            }
        } else {
            self.items.push(incoming);
        }

        if self.scroll_offset_y > 24.0 || self.drag.is_some() {
            self.pending_new_items = self.pending_new_items.saturating_add(1);
        } else {
            self.pending_new_items = 0;
        }
    }

    /// Moves a clip inside the active tab's manual order and returns the new full ordered IDs.
    pub fn move_item_manual(&mut self, from_idx: usize, to_idx: usize) -> Option<Vec<ClipId>> {
        if !self.can_reorder_manually() {
            return None;
        }
        let mut ids: Vec<ClipId> = self.filtered_items().into_iter().map(|i| i.id).collect();
        if from_idx >= ids.len() || ids.len() < 2 {
            return None;
        }
        let to = to_idx.min(ids.len() - 1);
        if from_idx == to {
            return None;
        }
        let moved = ids.remove(from_idx);
        ids.insert(to, moved);
        for (pos, cid) in ids.iter().enumerate() {
            if let Some(item) = self.items.iter_mut().find(|i| i.id == *cid) {
                item.manual_order = Some(pos as i64);
            }
        }
        self.selected_id = Some(moved);
        Some(ids)
    }

    /// Moves a snippet inside manual order and returns the new snippet ID order.
    pub fn move_snippet_manual(&mut self, from_idx: usize, to_idx: usize) -> Option<Vec<i64>> {
        if self.tab != ActiveTab::Snippets || !self.can_reorder_manually() {
            return None;
        }
        if from_idx >= self.snippets.len() || self.snippets.len() < 2 {
            return None;
        }
        let to = to_idx.min(self.snippets.len() - 1);
        if from_idx == to {
            return None;
        }
        let moved = self.snippets.remove(from_idx);
        self.snippets.insert(to, moved);
        Some(self.snippets.iter().map(|s| s.id).collect())
    }

    /// Clears manual order on all currently visible items so they fall back to timestamp order.
    pub fn reset_manual_order(&mut self) {
        for item in &mut self.items {
            item.manual_order = None;
        }
    }

    pub fn filtered_snippets(&self) -> Vec<&SnippetTemplate> {
        let q = self.query.trim().to_ascii_lowercase();
        self.snippets
            .iter()
            .filter(|s| {
                q.is_empty()
                    || s.alias.to_ascii_lowercase().contains(&q)
                    || s.title.to_ascii_lowercase().contains(&q)
                    || s.template.to_ascii_lowercase().contains(&q)
            })
            .collect()
    }

    pub fn stabilize_selection(&mut self) {
        let ids: Vec<ClipId> = self.filtered_items().into_iter().map(|i| i.id).collect();
        if ids.is_empty() {
            self.selected_id = None;
            self.scroll_offset = 0;
            return;
        }
        if let Some(cur) = self.selected_id {
            if let Some(pos) = ids.iter().position(|&id| id == cur) {
                if pos < self.scroll_offset {
                    self.scroll_offset = pos;
                } else if pos >= self.scroll_offset + self.page_size {
                    self.scroll_offset = pos + 1 - self.page_size;
                }
                return;
            }
        }
        self.selected_id = Some(ids[0]);
        self.scroll_offset = 0;
    }

    pub fn move_selection(&mut self, delta: isize) {
        let ids: Vec<ClipId> = self.filtered_items().into_iter().map(|i| i.id).collect();
        if ids.is_empty() {
            self.selected_id = None;
            return;
        }
        let cur_idx = self
            .selected_id
            .and_then(|id| ids.iter().position(|&x| x == id))
            .unwrap_or(0) as isize;
        let next = (cur_idx + delta).clamp(0, ids.len() as isize - 1) as usize;
        self.selected_id = Some(ids[next]);
        if next < self.scroll_offset {
            self.scroll_offset = next;
        } else if next >= self.scroll_offset + self.page_size {
            self.scroll_offset = next + 1 - self.page_size;
        }
    }

    pub fn toggle_pin_selected(&mut self) -> Option<(ClipId, bool)> {
        let sel = self.selected_id?;
        let mut out = None;
        if let Some(item) = self.items.iter_mut().find(|i| i.id == sel) {
            item.pinned = !item.pinned;
            let text = if item.pinned {
                "Pinned item".to_string()
            } else {
                "Unpinned item".to_string()
            };
            self.status = Some(StatusNotice {
                text,
                is_error: false,
            });
            out = Some((sel, item.pinned));
        }
        self.stabilize_selection();
        out
    }

    pub fn delete_selected_with_undo(&mut self) -> Option<ClipId> {
        let sel = self.selected_id?;
        if let Some(pos) = self.items.iter().position(|i| i.id == sel) {
            let removed = self.items.remove(pos);
            self.undo_delete = Some(UndoDelete {
                item: removed,
                index: pos,
            });
            self.status = Some(StatusNotice {
                text: "Item deleted".into(),
                is_error: false,
            });
            self.stabilize_selection();
            return Some(sel);
        }
        None
    }

    pub fn undo_last_delete(&mut self) -> Option<DisplayItem> {
        if let Some(undo) = self.undo_delete.take() {
            let idx = undo.index.min(self.items.len());
            let id = undo.item.id;
            let cloned = undo.item.clone();
            self.items.insert(idx, undo.item);
            self.selected_id = Some(id);
            self.status = Some(StatusNotice {
                text: "Restored item.".into(),
                is_error: false,
            });
            self.stabilize_selection();
            return Some(cloned);
        }
        None
    }

    pub fn open_preview_for(&mut self, id: ClipId) {
        // P0 lifecycle rule: opening Preview MUST immediately dismiss context menu.
        self.show_actions = false;
        self.show_transforms = false;
        self.transform_preview = None;
        self.show_settings = false;
        self.selected_id = Some(id);
        if self.preview_mode == PreviewMode::Embedded {
            self.show_preview = true;
        }

        if self.preview_behavior == PreviewBehavior::Replace {
            self.preview_tabs = vec![PreviewTab {
                clip_id: id,
                edit_mode: false,
                draft_text: String::new(),
                image_view: ImageViewState::default(),
            }];
            self.active_preview_tab = 0;
            return;
        }

        if let Some(pos) = self.preview_tabs.iter().position(|t| t.clip_id == id) {
            self.active_preview_tab = pos;
            return;
        }

        if self.preview_tabs.len() >= MAX_PREVIEW_TABS {
            self.preview_tabs.remove(0);
        }
        self.preview_tabs.push(PreviewTab {
            clip_id: id,
            edit_mode: false,
            draft_text: String::new(),
            image_view: ImageViewState::default(),
        });
        self.active_preview_tab = self.preview_tabs.len() - 1;
    }

    pub fn close_preview_tab(&mut self, index: usize) {
        if index < self.preview_tabs.len() {
            self.preview_tabs.remove(index);
            if self.preview_tabs.is_empty() {
                self.show_preview = false;
                self.active_preview_tab = 0;
            } else {
                self.active_preview_tab = self.active_preview_tab.min(self.preview_tabs.len() - 1);
                self.selected_id = Some(self.preview_tabs[self.active_preview_tab].clip_id);
            }
        }
    }

    pub fn dismiss_all_menus(&mut self) {
        self.show_actions = false;
        self.show_transforms = false;
        self.transform_preview = None;
    }

    pub fn selected_item(&self) -> Option<&DisplayItem> {
        let sel = self.selected_id?;
        self.items.iter().find(|i| i.id == sel)
    }

    pub fn demo_items() -> Vec<DisplayItem> {
        let base_ts = 1_798_180_000_000i64;
        let full_img = demo_fullres_screenshot(960, 540);
        let mut thumb = crate::core::image_decode::make_rounded_thumbnail(&full_img, 128, 12.0);
        // Ensure outer corners stay clean alpha=0 for rounded History rendering.
        let _ = &mut thumb;
        vec![
            DisplayItem {
                id: ClipId(1),
                kind: SemanticKind::Code,
                preview: "pub fn search(query: &str) -> Vec<SearchHit>".into(),
                detail: "index.find(query, 50)".into(),
                source_app: "VS Code".into(),
                relative_time: "Just now".into(),
                copy_count: 2,
                paste_attempt_count: 0,
                byte_len: 128,
                pinned: true,
                is_rich: false,
                created_at: base_ts + 700_000,
                last_copied_at: base_ts + 700_000,
                last_used_at: base_ts + 700_000,
                manual_order: Some(0),
                thumbnail: None,
            },
            DisplayItem {
                id: ClipId(2),
                kind: SemanticKind::Url,
                preview: "https://github.com/glyph-clipboard/releases?utm_source=demo".into(),
                detail: "Clean URL action available".into(),
                source_app: "Microsoft Edge".into(),
                relative_time: "2m ago".into(),
                copy_count: 1,
                paste_attempt_count: 0,
                byte_len: 60,
                pinned: true,
                is_rich: false,
                created_at: base_ts + 600_000,
                last_copied_at: base_ts + 600_000,
                last_used_at: base_ts + 650_000,
                manual_order: Some(1),
                thumbnail: None,
            },
            DisplayItem {
                id: ClipId(3),
                kind: SemanticKind::PlainText,
                preview: "Hoàn thiện giao diện Fluent 2 và kiểm tra tiếng Việt.".into(),
                detail: "Plain text · NFC normalized".into(),
                source_app: "Notepad".into(),
                relative_time: "5m ago".into(),
                copy_count: 1,
                paste_attempt_count: 0,
                byte_len: 69,
                pinned: true,
                is_rich: false,
                created_at: base_ts + 500_000,
                last_copied_at: base_ts + 500_000,
                last_used_at: base_ts + 500_000,
                manual_order: Some(2),
                thumbnail: None,
            },
            DisplayItem {
                id: ClipId(4),
                kind: SemanticKind::Color,
                preview: "#91AFFF".into(),
                detail: "RGB(145, 175, 255)".into(),
                source_app: "Figma".into(),
                relative_time: "12m ago".into(),
                copy_count: 1,
                paste_attempt_count: 0,
                byte_len: 7,
                pinned: true,
                is_rich: false,
                created_at: base_ts + 400_000,
                last_copied_at: base_ts + 400_000,
                last_used_at: base_ts + 400_000,
                manual_order: Some(3),
                thumbnail: None,
            },
            DisplayItem {
                id: ClipId(5),
                kind: SemanticKind::Json,
                preview: "{\"status\":\"ok\",\"renderer\":\"tiny-skia\"}".into(),
                detail: "JSON object · 2 keys".into(),
                source_app: "Windows Terminal".into(),
                relative_time: "18m ago".into(),
                copy_count: 3,
                paste_attempt_count: 0,
                byte_len: 38,
                pinned: false,
                is_rich: false,
                created_at: base_ts + 300_000,
                last_copied_at: base_ts + 300_000,
                last_used_at: base_ts + 300_000,
                manual_order: Some(4),
                thumbnail: None,
            },
            DisplayItem {
                id: ClipId(6),
                kind: SemanticKind::Image,
                preview: "Screenshot · 960 × 540".into(),
                detail: "PNG/DIB · 32-bit BGRA".into(),
                source_app: "Snipping Tool".into(),
                relative_time: "24m ago".into(),
                copy_count: 1,
                paste_attempt_count: 0,
                byte_len: (960 * 540 * 4) as u64,
                pinned: false,
                is_rich: false,
                created_at: base_ts + 200_000,
                last_copied_at: base_ts + 200_000,
                last_used_at: base_ts + 200_000,
                manual_order: Some(5),
                thumbnail: Some((thumb.width, thumb.height, thumb.rgba)),
            },
            DisplayItem {
                id: ClipId(7),
                kind: SemanticKind::Path,
                preview: "C:\\Users\\Dev\\glyph-clipboard\\src\\main.rs".into(),
                detail: "Local file path".into(),
                source_app: "Explorer".into(),
                relative_time: "1h ago".into(),
                copy_count: 1,
                paste_attempt_count: 0,
                byte_len: 40,
                pinned: false,
                is_rich: false,
                created_at: base_ts + 100_000,
                last_copied_at: base_ts + 100_000,
                last_used_at: base_ts + 100_000,
                manual_order: Some(6),
                thumbnail: None,
            },
        ]
    }
}

/// Generates a realistic multi-line Vietnamese clipboard item (2,000+ bytes) for testing
/// untruncated Preview and multi-line Edit rendering.
pub fn demo_long_text() -> String {
    "ra (không còn lỗi lặp UI hoặc icon mặc định):\n\n\
     1. glyph_v72_preview_multitab_json.png — icon G thật trên thanh tiêu đề Windows, \
     đúng 1 thanh tab (Screenshot ×, JSON ×, Rust ×), không còn nút Back/Close trùng, \
     JSON syntax highlight + Copy formatted / Copy compact.\n\n\
     2. glyph_v72_preview_image.png — icon G thật trên thanh tiêu đề Windows, \
     ảnh full-res 960 × 540, Copy original, Save image, − 100% + Fit.\n\n\
     3. glyph_v72_partial_scroll_clip.png — cuộn lửng, hàng trên bị cắt phẳng tại mép viewport, \
     footer ↑ ↓ Navigate · Enter Paste nằm trong vùng nền đục độc lập, không bị đè.\n\n\
     Ghi chú sử dụng hằng ngày:\n\
     - Bấm Win+V để mở popup nổi (không tạo tab trên taskbar).\n\
     - Bấm đúp biểu tượng GLYPH trên system tray để mở hoặc đưa popup lên trước.\n\
     - Đóng cửa sổ popup bằng nút × hoặc Esc chỉ ẩn cửa sổ; tiến trình nền, clipboard listener \
       và phím tắt Win+V vẫn chạy liên tục cho đến khi bạn chọn Exit GLYPH trong menu khay.\n\
     - Mọi bản ghi văn bản dài, mã nguồn và JSON đều được giải mã đầy đủ từ kho lưu trữ mã hóa \
       AES-256-GCM khi mở Preview hoặc Edit, không bao giờ cắt theo dòng xem trước 72 ký tự.\n\
     - Có thể dùng tổ hợp Shift+Enter để dán văn bản thuần, Ctrl+Enter để chỉ copy, \
       Ctrl+O để mở cửa sổ Preview độc lập và Ctrl+P để ghim mục quan trọng.\n\
     - Toàn bộ dữ liệu nằm hoàn toàn offline trên máy cục bộ (%LOCALAPPDATA%\\glyph-clipboard), \
       không đồng bộ đám mây, không gửi nội dung ra ngoài và không sử dụng WebView2 hay Electron.\n\n\
     Hoàn tất kiểm thử đầy đủ tiếng Việt có dấu: ă â đ ê ô ơ ư Ă Â Đ Ê Ô Ơ Ư — \
     sắc, huyền, hỏi, ngã, nặng."
        .into()
}

/// Generates a crisp full-resolution synthetic UI mockup screenshot for isolated `--demo` preview.
pub fn demo_fullres_screenshot(w: u32, h: u32) -> crate::core::image_decode::DecodedImage {
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let sidebar_w = w / 4;
    for y in 0..h {
        for x in 0..w {
            let (r, g, b) = if y < 44 {
                // Window titlebar strip
                if x > w - 110 && x < w - 92 && y > 15 && y < 29 {
                    (239, 98, 98)
                } else {
                    (26, 30, 40)
                }
            } else if x < sidebar_w {
                // Left sidebar with crisp horizontal nav bars
                if (y >= 80 && y < 104 && x >= 24 && x < sidebar_w - 28)
                    || (y >= 122 && y < 140 && x >= 24 && x < sidebar_w - 50)
                    || (y >= 158 && y < 176 && x >= 24 && x < sidebar_w - 40)
                    || (y >= 194 && y < 212 && x >= 24 && x < sidebar_w - 64)
                {
                    (168, 192, 255)
                } else {
                    (34, 39, 52)
                }
            } else if y >= 78 && y < 126 && x >= sidebar_w + 48 && x < w - 140 {
                // Primary headline block
                (145, 175, 255)
            } else if y >= 156 && y < 176 && x >= sidebar_w + 48 && x < w - 210 {
                (186, 198, 224)
            } else if y >= 196 && y < 216 && x >= sidebar_w + 48 && x < w - 280 {
                (156, 172, 202)
            } else if y >= 260 && y < 410 && x >= sidebar_w + 48 && x < w - 48 {
                // Crisp preview card inside screenshot
                if y < 263 || y >= 407 || x < sidebar_w + 51 || x >= w - 51 {
                    (78, 92, 122)
                } else if y >= 294 && y < 312 && x >= sidebar_w + 76 && x < w - 240 {
                    (121, 226, 255)
                } else if y >= 328 && y < 344 && x >= sidebar_w + 76 && x < w - 160 {
                    (164, 214, 152)
                } else if y >= 358 && y < 374 && x >= sidebar_w + 76 && x < w - 320 {
                    (224, 186, 126)
                } else {
                    (22, 26, 35)
                }
            } else if y >= 442 && y < 492 && x >= w - 220 && x < w - 48 {
                // Accent CTA button
                (145, 175, 255)
            } else {
                // Clean dark grid surface so 1:1 full-res crispness is immediately visible
                if x % 48 == 0 || y % 48 == 0 {
                    (244, 246, 250)
                } else {
                    (236, 240, 247)
                }
            };
            let idx = ((y * w + x) * 4) as usize;
            rgba[idx] = r;
            rgba[idx + 1] = g;
            rgba[idx + 2] = b;
            rgba[idx + 3] = 255;
        }
    }
    crate::core::image_decode::DecodedImage { width: w, height: h, rgba }
}
